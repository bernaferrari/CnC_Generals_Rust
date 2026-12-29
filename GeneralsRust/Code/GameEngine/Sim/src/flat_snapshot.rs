//! Explicit save schemas for types whose in-memory organization can evolve.

/// Serialize a flat record in declaration order, borrowing every field on write.
/// The restore expression assembles the runtime components from owned values.
/// Use a trailing `if cfg_predicate` on a mapping for conditional fields.
#[macro_export]
macro_rules! flat_snapshot {
    ($ty:ident, $label:literal, {
        $($(#[$attr:meta])* $key:ident : $field:ty => $($path:ident $( ( $($arg:literal),* ) )?).+ $(if $cfg:meta)?,)*
    } |$saved:ident| $restore:expr) => {
        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> ::core::result::Result<S::Ok, S::Error> {
                #[derive(serde::Serialize)]
                #[serde(rename = $label)]
                struct Borrowed<'a> {
                    $($(#[cfg($cfg)])? $(#[$attr])* $key: &'a $field,)*
                }
                serde::Serialize::serialize(&Borrowed {
                    $($(#[cfg($cfg)])? $key: &self.$($path $( ( $($arg),* ) )?).+,)*
                }, serializer)
            }
        }

        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> ::core::result::Result<Self, D::Error> {
                #[derive(serde::Deserialize)]
                #[serde(rename = $label)]
                struct Saved {
                    $($(#[cfg($cfg)])? $(#[$attr])* $key: $field,)*
                }
                let $saved = <Saved as serde::Deserialize>::deserialize(deserializer)?;
                Ok($restore)
            }
        }
    };
}
