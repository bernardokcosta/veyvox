use std::{
    sync::{Arc, OnceLock},
    thread,
};

use tokio::{sync::Semaphore, task};

use crate::{Failure, Result};

/// Hashes and checks passwords. That is slow on purpose, so only so many at a time:
/// a flood of attempts must not take the processor from everybody else.
#[derive(Clone)]
pub(crate) struct Passwords {
    cost: u32,
    slots: Arc<Semaphore>,
    /// The hash of nobody's password.
    nobody: Arc<OnceLock<String>>,
}

/// What a hash of bcrypt begins with.
const BCRYPT: &str = "$2";

impl Passwords {
    pub(crate) fn new(cost: u32) -> Self {
        let processors = thread::available_parallelism().map_or(1, usize::from);
        Self {
            cost,
            slots: Arc::new(Semaphore::new((processors / 2).max(1))),
            nobody: Arc::default(),
        }
    }

    pub(crate) async fn hash(&self, password: String) -> Result<String> {
        let cost = self.cost;
        self.run(move || {
            bcrypt::hash(password, cost).map_err(|error| Failure::Broken(error.to_string()))
        })
        .await
    }

    /// False also for a stored value that is no hash, such as the one of a bot. That
    /// takes as long, so that nobody finds out which names there are.
    pub(crate) async fn verify(&self, password: String, hash: String) -> Result<bool> {
        let (cost, nobody) = (self.cost, Arc::clone(&self.nobody));
        self.run(move || {
            if hash.starts_with(BCRYPT) {
                return Ok(bcrypt::verify(password, &hash).unwrap_or(false));
            }
            let hash = nobody.get_or_init(|| bcrypt::hash("nobody", cost).unwrap_or_default());
            let _ = bcrypt::verify(password, hash);
            Ok(false)
        })
        .await
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let _slot = self
            .slots
            .acquire()
            .await
            .map_err(|error| Failure::Broken(error.to_string()))?;
        task::spawn_blocking(work)
            .await
            .map_err(|error| Failure::Broken(error.to_string()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn verify_accepts_only_the_password_that_was_hashed() {
        let passwords = Passwords::new(4);
        let hash = passwords.hash("correct horse".to_owned()).await.unwrap();

        assert!(
            passwords
                .verify("correct horse".to_owned(), hash.clone())
                .await
                .unwrap()
        );
        assert!(
            !passwords
                .verify("Correct horse".to_owned(), hash)
                .await
                .unwrap()
        );
        assert!(
            !passwords
                .verify(String::new(), String::new())
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn verify_takes_as_long_without_a_hash_and_says_no() {
        let passwords = Passwords::new(10);
        let hash = passwords.hash("secret".to_owned()).await.unwrap();
        let time = async |password: &str, hash: &str| {
            let start = std::time::Instant::now();
            let is_right = passwords
                .verify(password.to_owned(), hash.to_owned())
                .await
                .unwrap();
            (is_right, start.elapsed())
        };
        // The first one makes the hash to compare with.
        time("nobody", "").await;

        let (_, real) = time("wrong", &hash).await;
        let (is_right, none) = time("nobody", "").await;

        assert!(!is_right);
        assert!(none > real / 4, "{none:?} and {real:?}");
    }

    #[tokio::test]
    async fn verify_accepts_a_hash_of_the_typescript_server() {
        // bcryptjs.hashSync('password123', 4)
        let hash = include_str!("../../tests/fixtures/bcryptjs.txt")
            .trim()
            .to_owned();

        assert!(
            Passwords::new(4)
                .verify("password123".to_owned(), hash)
                .await
                .unwrap()
        );
    }
}
