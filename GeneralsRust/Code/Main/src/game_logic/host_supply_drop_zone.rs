//! Host integration for world-owned supply-drop timers.

pub use generals_sim::supply_drop_zone::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;

    #[test]
    fn template_detects_supply_drop_zone() {
        assert!(is_supply_drop_zone_template("AmericaSupplyDropZone"));
        assert!(is_supply_drop_zone_template("AirF_AmericaSupplyDropZone"));
        assert!(is_supply_drop_zone_template("SupW_AmericaSupplyDropZone"));
        assert!(is_supply_drop_zone_template("Lazr_AmericaSupplyDropZone"));
        assert!(is_supply_drop_zone_template("TestSupplyDropZone"));
        assert!(is_supply_drop_zone_structure("AmericaSupplyDropZone"));
        assert!(!is_supply_drop_zone_template("AmericaSupplyCenter"));
        assert!(!is_supply_drop_zone_template("GLABlackMarket"));
        assert!(!is_supply_drop_zone_template("TechOilDerrick"));
        assert!(!is_supply_drop_zone_template("AmericaCommandCenter"));
        // Payload crates must not match structure residual (false-positive guard).
        assert!(!is_supply_drop_zone_template("SupplyDropZoneCrate"));
        assert!(!is_supply_drop_zone_template("TestSupplyDropZoneCrate"));
        assert!(!is_supply_drop_zone_template("AmericaCrateParachute"));
    }

    #[test]
    fn legal_income_source_matrix() {
        assert!(is_legal_supply_drop_zone_income_source(true, true, false));
        assert!(!is_legal_supply_drop_zone_income_source(false, true, false));
        assert!(!is_legal_supply_drop_zone_income_source(true, false, false));
        assert!(!is_legal_supply_drop_zone_income_source(true, true, true));
    }

    #[test]
    fn drop_interval_and_cash_match_retail() {
        assert_eq!(SUPPLY_DROP_ZONE_DELAY_MS, 120_000);
        assert_eq!(SUPPLY_DROP_ZONE_INTERVAL_FRAMES, 3600);
        assert_eq!(drop_interval_frames_from_ms(120_000), 3600);
        assert_eq!(SUPPLY_DROP_ZONE_CRATE_COUNT, 6);
        assert_eq!(SUPPLY_DROP_ZONE_MONEY_PER_CRATE, 250);
        assert_eq!(SUPPLY_DROP_ZONE_DROP_CASH, 1500);
        assert_eq!(SUPPLY_DROP_ZONE_SUPPLY_LINES_BOOST_PER_CRATE, 25);
        assert_eq!(SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES, 1650);
        assert_eq!(drop_cash_amount(false), 1500);
        assert_eq!(drop_cash_amount(true), 1650);

        let mut reg = HostSupplyDropZoneRegistry::new();
        let id = ObjectId(1);
        assert_eq!(
            reg.try_drop(id, 0, SUPPLY_DROP_ZONE_DROP_CASH, 0),
            0,
            "first observation schedules without drop"
        );
        assert_eq!(reg.try_drop(id, 3600, SUPPLY_DROP_ZONE_DROP_CASH, 0), 1500);
        assert_eq!(reg.try_drop(id, 3600, SUPPLY_DROP_ZONE_DROP_CASH, 0), 0);
        assert_eq!(reg.try_drop(id, 7200, SUPPLY_DROP_ZONE_DROP_CASH, 0), 1500);
        assert_eq!(reg.drops(), 2);
        assert_eq!(reg.flights_started(), 2);
        assert_eq!(reg.cash_total(), 3000);
    }

    #[test]
    fn supply_lines_boost_tracked() {
        let mut reg = HostSupplyDropZoneRegistry::new();
        let id = ObjectId(2);
        let amount = SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES;
        let boost = amount - SUPPLY_DROP_ZONE_DROP_CASH;
        assert_eq!(reg.try_drop(id, 0, amount, boost), 0);
        assert_eq!(reg.try_drop(id, 3600, amount, boost), 1650);
        assert_eq!(reg.supply_lines_boost_cash_total(), 150);
    }

    #[test]
    fn start_flight_then_payload_cash_delayed() {
        let mut reg = HostSupplyDropZoneRegistry::new();
        let id = ObjectId(3);
        assert!(!reg.try_start_flight(id, 0));
        assert!(reg.try_start_flight(id, 3600));
        assert_eq!(reg.flights_started(), 1);
        assert_eq!(reg.drops(), 0);
        assert_eq!(reg.cash_total(), 0);
        reg.record_payload_cash(SUPPLY_DROP_ZONE_DROP_CASH, 0);
        assert_eq!(reg.drops(), 1);
        assert_eq!(reg.cash_total(), 1500);
    }

    #[test]
    fn reset_timer_matches_ocl_update() {
        // C++ OCLUpdate::resetTimer → setNextCreationFrame (OCLUpdate.cpp:199-225).
        let mut reg = HostSupplyDropZoneRegistry::new();
        let id = ObjectId(4);
        assert!(!reg.try_start_flight(id, 0));
        // Due at 3600; sabotage at frame 100 restarts the full interval.
        reg.reset_timer(id, 100);
        assert!(!reg.try_start_flight(id, 3600));
        assert!(reg.try_start_flight(id, 3700));
    }

}
