use std::collections::HashMap;

use game_engine::common::ini::INILoadType;
use game_engine::common::rts::{SpecialPowerStore, SpecialPowerTemplate, SpecialPowerType};

fn properties(values: &[(&str, &str)]) -> HashMap<String, String> {
    values
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

struct TestObject(bool);

