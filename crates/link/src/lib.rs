//! How the processes of Veyvox talk to each other: the server starts the others and
//! writes to their standard input, and they answer on their standard output. That
//! needs no port, no password, and ends when either side does.
//!
//! A message is its length in four bytes, lowest first, and then JSON.

pub mod process;
#[cfg(feature = "steady")]
pub mod steady;

use std::io;

use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// Nothing that is said gets near this. Whatever does is not a message.
const MAX_LENGTH: u32 = 4 * 1024 * 1024;

/// Reads the next message, `None` once the other side is gone.
///
/// # Errors
///
/// Fails if the link breaks, or if what comes is not a message.
pub async fn read<T: DeserializeOwned>(
    source: &mut (impl AsyncRead + Unpin),
) -> io::Result<Option<T>> {
    let length = match source.read_u32_le().await {
        Ok(length) => length,
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    };
    if length > MAX_LENGTH {
        return Err(io::Error::other(format!("a message of {length} bytes")));
    }

    let mut message = vec![0; usize::try_from(length).map_err(io::Error::other)?];
    source.read_exact(&mut message).await?;
    Ok(Some(serde_json::from_slice(&message)?))
}

/// Writes a message. It may wait in a buffer until the sink is flushed.
///
/// # Errors
///
/// Fails if the other side is gone.
pub async fn write<T: Serialize + Sync>(
    sink: &mut (impl AsyncWrite + Unpin),
    message: &T,
) -> io::Result<()> {
    let message = serde_json::to_vec(message)?;
    let length = u32::try_from(message.len()).map_err(io::Error::other)?;

    sink.write_u32_le(length).await?;
    sink.write_all(&message).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn messages_arrive_in_order_and_the_end_is_noticed() {
        let mut wire = Vec::new();
        write(&mut wire, &"one").await.unwrap();
        write(&mut wire, &"two").await.unwrap();

        let mut source = wire.as_slice();

        assert_eq!(
            read::<String>(&mut source).await.unwrap().as_deref(),
            Some("one")
        );
        assert_eq!(
            read::<String>(&mut source).await.unwrap().as_deref(),
            Some("two")
        );
        assert_eq!(read::<String>(&mut source).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_length_that_makes_no_sense_is_refused_before_anything_is_kept() {
        let mut source = &[0xff_u8; 8][..];

        assert!(read::<String>(&mut source).await.is_err());
    }
}
