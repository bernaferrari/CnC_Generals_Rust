use game_engine::common::game_common::VeterancyLevel;
use game_engine::common::ini::ini::INI;
use game_engine::common::language::Language;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::rts::player_template::{
    MAX_MP_STARTING_UNITS, PlayerTemplate, get_player_template_store, get_player_template_store_mut,
};
use std::sync::Mutex;

struct TestLockSlot(Mutex<()>);
impl std::ops::Deref for TestLockSlot {
    type Target = Mutex<()>;
    fn deref(&self) -> &Self::Target { &self.0 }
}
static TEST_LOCK: TestLockSlot = TestLockSlot(Mutex::new(()));

fn parse_player_templates(source: &str) {
    let mut ini = INI::new();
    ini.with_inline_source(source, |ini| {
        ini.parse_current_file()?;
        Ok(())
    })
    .expect("inline PlayerTemplate should parse via registered block");
}

