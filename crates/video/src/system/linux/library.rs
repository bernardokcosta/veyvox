//! Libraries of the system that not every computer has. A program that links to one does not
//! start without it, so they are looked for when somebody needs them.

/// Makes a type with functions of libraries, which are named and declared as in their headers.
macro_rules! functions {
    ($($library:ident = $file:literal {
        $($field:ident = $name:literal: $kind:ty,)*
    })*) => {
        /// The functions, as the headers declare them.
        pub(super) struct Functions {
            $($(pub(super) $field: $kind,)*)*
        }

        impl Functions {
            fn load() -> Result<Self, libloading::Error> {
                $(
                    // SAFETY: loading it only sets up its own things. It is never given back,
                    // so that its functions stay.
                    let $library = unsafe { libloading::Library::new($file)? };
                    let $library = Box::leak(Box::new($library));
                )*
                Ok(Self {
                    // SAFETY: the kinds are those of the headers.
                    $($($field: *unsafe { $library.get::<$kind>($name)? },)*)*
                })
            }
        }
    };
}

pub(super) use functions;
