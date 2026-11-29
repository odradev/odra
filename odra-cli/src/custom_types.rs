use std::ops::Deref;

use odra::schema::{SchemaCustomTypes, SchemaEvents};
use odra_schema::codec::CustomTypeSet;

#[derive(Debug, Default)]
/// CustomTypes is a struct that holds a set of custom types used in the Odra CLI.
pub struct CustomTypes {
    set: CustomTypeSet
}

impl CustomTypes {
    /// Returns a list of custom types used in the Odra CLI.
    pub fn register<T: SchemaCustomTypes + SchemaEvents>(&mut self) {
        self.set.extend(T::schema_types().into_iter().flatten());
        self.set
            .extend(<T as SchemaEvents>::custom_types().into_iter().flatten());
    }
}

impl Deref for CustomTypes {
    type Target = CustomTypeSet;

    fn deref(&self) -> &Self::Target {
        &self.set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::{TestContract, TestCounterFactory};

    fn names(types: &CustomTypes) -> Vec<String> {
        types.iter().map(|ty| ty.name().to_string()).collect()
    }

    #[test]
    fn registers_the_argument_and_the_event_types() {
        let mut types = CustomTypes::default();
        types.register::<TestContract>();
        assert!(
            names(&types).contains(&"Status".to_string()),
            "{:?}",
            names(&types)
        );
        types.register::<TestCounterFactory>();
        assert!(
            names(&types).contains(&"TestCounterFactoryContractDeployed".to_string()),
            "{:?}",
            names(&types)
        );
    }
}
