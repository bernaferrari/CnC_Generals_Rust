use super::*;

fn model_condition_bit(name: &str) -> u128 {
    let index = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(name)
        .expect("known C++ ModelCondition flag");
    let shift = u32::try_from(index).expect("condition bit fits u32");
    1u128
        .checked_shl(shift)
        .expect("condition bit fits retained u128 bank")
}

mod object_fields;
mod draw_state;
mod hierarchy_and_weapons;
