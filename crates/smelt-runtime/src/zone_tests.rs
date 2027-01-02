// Named time zones. The offsets are those Node 24 answers for the same time values.

/// Seconds ahead of UTC at a time value.
fn offset(zone: &str, time: i64) -> i32 {
    smelt_zone_named(zone).expect("the zone is known").offset(time)
}

/// The same for the clocks' own time.
fn wall(zone: &str, time: i64) -> i32 {
    smelt_zone_named(zone).expect("the zone is known").wall_offset(time)
}

#[test]
fn an_offset_follows_the_rules_of_its_year() {
    // Rome: 1 January and 1 July 2024, the change of 31 March 2024, and summer and winter of the year 9000.
    assert_eq!(offset("Europe/Rome", 1_704_067_200_000), 3_600);
    assert_eq!(offset("Europe/Rome", 1_719_792_000_000), 7_200);
    assert_eq!(offset("Europe/Rome", 1_711_846_799_999), 3_600);
    assert_eq!(offset("Europe/Rome", 1_711_846_800_000), 7_200);
    assert_eq!(offset("Europe/Rome", 221_860_857_600_000), 7_200);
    assert_eq!(offset("Europe/Rome", 221_876_496_000_000), 3_600);
    // Before there were time zones the sun gave the time.
    assert_eq!(offset("Europe/Rome", -8_640_000_000_000_000), 2_996);
}

#[test]
fn a_skipped_or_repeated_time_has_the_offset_before_the_change() {
    // 02:30 on 31 March 2024 does not exist in Rome, 02:30 on 27 October 2024 does twice.
    assert_eq!(wall("Europe/Rome", 1_711_852_200_000), 3_600);
    assert_eq!(wall("Europe/Rome", 1_711_854_000_000), 7_200);
    assert_eq!(wall("Europe/Rome", 1_729_996_200_000), 7_200);
    assert_eq!(wall("Europe/Rome", 1_729_998_000_000), 3_600);
}

#[test]
fn the_zones_only_node_has_are_known() {
    for (name, zone) in SMELT_OLD_ZONES {
        let found = smelt_zone_named(name).expect("the zone is known");
        assert_eq!(found.name, if name.starts_with("SystemV/") { name } else { zone }, "{name}");
    }
    assert_eq!(offset("IST", 0), 19_800);
    // System V had summer time all through January 1974, and none before 1902.
    assert_eq!(offset("SystemV/EST5EDT", 127_785_600_000), -14_400);
    assert_eq!(offset("SystemV/EST5EDT", 159_321_600_000), -18_000);
    assert_eq!(offset("SystemV/EST5EDT", -2_161_000_000_000), -18_000);
    assert!(smelt_zone_named("Europe/Atlantis").is_none());
}
