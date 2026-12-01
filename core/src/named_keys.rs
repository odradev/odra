/// Creates an Odra module that stores a single value under a given named key.
///
/// The module has two methods: `set` and `get`.
/// If the value is not set and an error is passed as the fourth argument, `get` will revert with the provided error.
#[macro_export]
macro_rules! single_value_storage {
    ($name:ident, $value_ty:ty, $key:expr, $err:expr) => {
        #[odra::module(layout = odra::schema::named_key::<$value_ty>($key))]
        pub struct $name;

        impl $name {
            pub fn set(&self, value: $value_ty) {
                odra::module::Module::env(self).set_named_value($key, value);
            }

            pub fn get(&self) -> $value_ty {
                let value = odra::module::Module::env(self).get_named_value($key);
                odra::prelude::UnwrapOrRevert::unwrap_or_revert_with(value, self, $err)
            }
        }
    };
    ($name:ident, $value_ty:ty, $key:expr) => {
        #[odra::module(layout = odra::schema::named_key::<$value_ty>($key))]
        pub struct $name;

        impl $name {
            pub fn set(&self, value: $value_ty) {
                odra::module::Module::env(self).set_named_value($key, value);
            }

            pub fn get(&self) -> Option<$value_ty> {
                odra::module::Module::env(self).get_named_value($key)
            }
        }
    };
}

/// Creates an Odra module that stores a values in a given dictionary.
///
/// The module has three methods: `set`, `get` and `init`.
/// The `key` argument of `set` and `get` is used as a dictionary key.
/// The `init` method initializes the dictionary with the given name.
#[macro_export]
macro_rules! key_value_storage {
    ($name:ident, $dict:expr, $value_type:ty) => {
        #[odra::module(layout = odra::schema::dictionary::<odra::prelude::String, $value_type>($dict, odra::schema::KeyEncoding::Utf8))]
        pub struct $name;

        impl $name {
            pub fn set(&self, key: &str, value: $value_type) {
                odra::module::Module::env(self)
                    .set_dictionary_value($dict, key.as_bytes(), value);
            }

            pub fn get(&self, key: &str) -> Option<$value_type> {
                odra::module::Module::env(self).get_dictionary_value($dict, key.as_bytes())
            }

            pub fn init(&self) {
                odra::module::Module::env(self).init_dictionary($dict);
            }
        }
    };
}

/// Creates an Odra module that stores a values in a given dictionary.
///
/// The module has three methods: `set`, `get` and `init`.
/// The `key` argument of `set` and `get` is base64-encoded and then used as a dictionary key.
/// The `init` method initializes the dictionary with the given name.
#[macro_export]
macro_rules! base64_encoded_key_value_storage {
    ($name:ident, $dict:expr, $key:ty, $value_type:ty) => {
        #[odra::module(layout = odra::schema::dictionary::<$key, $value_type>($dict, odra::schema::KeyEncoding::Base64))]
        pub struct $name;

        impl $name {
            pub fn set(&self, key: &$key, value: $value_type) {
                let encoded_key = Self::key(self, key);
                odra::module::Module::env(self)
                    .set_dictionary_value($dict, encoded_key.as_bytes(), value);
            }

            pub fn get(&self, key: &$key) -> Option<$value_type> {
                let encoded_key = Self::key(self, key);
                odra::module::Module::env(self)
                    .get_dictionary_value($dict, encoded_key.as_bytes())
            }

            pub fn init(&self) {
                odra::module::Module::env(self).init_dictionary($dict);
            }

            #[inline]
            fn key<R: odra::module::Revertible>(rev: &R, key: &$key) -> odra::prelude::String {
                let key = odra::casper_types::bytesrepr::ToBytes::to_bytes(key);
                let preimage = odra::prelude::UnwrapOrRevert::unwrap_or_revert(key, rev);
                odra::utils::base64_encode(&preimage)
            }
        }
    };
}

/// Creates an Odra module that stores a single value under a given key of a given dictionary, so
/// several values, collections included, can share one dictionary (and one named key).
///
/// The storage layout describes the whole dictionary, keyed by UTF-8 strings; the module uses `$key`.
///
/// The module has three methods: `set`, `get` and `init`. The dictionary is created by `init`, or on
/// the first access otherwise.
#[macro_export]
macro_rules! dictionary_value_storage {
    ($name:ident, $value_ty:ty, $dict:expr, $key:expr) => {
        #[odra::module(layout = odra::schema::dictionary::<odra::prelude::String, $value_ty>($dict, odra::schema::KeyEncoding::Utf8))]
        pub struct $name;

        impl $name {
            pub fn set(&self, value: $value_ty) {
                odra::module::Module::env(self)
                    .set_dictionary_value($dict, $key.as_bytes(), value);
            }

            pub fn get(&self) -> Option<$value_ty> {
                odra::module::Module::env(self).get_dictionary_value($dict, $key.as_bytes())
            }

            pub fn init(&self) {
                odra::module::Module::env(self).init_dictionary($dict);
            }
        }
    };
}

/// Creates an Odra module that stores a values in a given dictionary.
///
/// The module has three methods: `set`, `get` and `init`.
/// The `key1` and `key2` arguments of `set` and `get` are converted to bytes, combined into a single bytes vector,
/// and finally hex-encoded and then used as a dictionary key.
/// The `init` method initializes the dictionary with the given name.
#[macro_export]
macro_rules! compound_key_value_storage {
    ($name:ident, $dict:expr, $k1_type:ty, $k2_type:ty, $value_type:ty) => {
        #[odra::module(layout = odra::schema::dictionary::<($k1_type, $k2_type), $value_type>($dict, odra::schema::KeyEncoding::HexHash))]
        pub struct $name;

        impl $name {
            pub fn set(&self, key1: &$k1_type, key2: &$k2_type, value: $value_type) {
                let mut key = [0u8; 64];
                let mut preimage = odra::prelude::Vec::new();
                let key1 = odra::casper_types::bytesrepr::ToBytes::to_bytes(key1);
                let key2 = odra::casper_types::bytesrepr::ToBytes::to_bytes(key2);
                preimage.extend_from_slice(&odra::prelude::UnwrapOrRevert::unwrap_or_revert(key1, self));
                preimage.extend_from_slice(&odra::prelude::UnwrapOrRevert::unwrap_or_revert(key2, self));

                let env = odra::module::Module::env(self);
                let key_bytes = env.hash(&preimage);
                odra::utils::hex_to_slice(&key_bytes, &mut key);
                env.set_dictionary_value($dict, &key, value);
            }

            pub fn get_or_default(&self, key1: &$k1_type, key2: &$k2_type) -> $value_type {
                let mut key = [0u8; 64];
                let mut preimage = odra::prelude::Vec::new();
                let key1 = odra::casper_types::bytesrepr::ToBytes::to_bytes(key1);
                let key2 = odra::casper_types::bytesrepr::ToBytes::to_bytes(key2);
                preimage.extend_from_slice(&odra::prelude::UnwrapOrRevert::unwrap_or_revert(key1, self));
                preimage.extend_from_slice(&odra::prelude::UnwrapOrRevert::unwrap_or_revert(key2, self));

                let env = odra::module::Module::env(self);
                let key_bytes = env.hash(&preimage);
                odra::utils::hex_to_slice(&key_bytes, &mut key);
                env.get_dictionary_value($dict, &key).unwrap_or_default()
            }

            pub fn init(&self) {
                odra::module::Module::env(self).init_dictionary($dict);
            }
        }
    };
    ($name:ident, $dict:expr, $k1_type:ty, $value_type:ty) => {
        $crate::compound_key_value_storage!($name, $dict, $k1_type, $k1_type, $value_type);
    };
}
