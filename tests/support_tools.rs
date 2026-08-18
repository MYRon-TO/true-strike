mod support;

#[test]
fn small_rgb_helpers_produce_compact_known_pixels() {
    let solid = support::solid_rgb(2, 2, [1, 2, 3]);
    assert_eq!(solid.pixels, vec![1, 2, 3, 1, 2, 3, 1, 2, 3, 1, 2, 3]);

    let coordinates = support::rgb_by_coordinate(2, 2, |x, y| [x as u8, y as u8, 9]);
    assert_eq!(coordinates.pixels, vec![0, 0, 9, 1, 0, 9, 0, 1, 9, 1, 1, 9]);
}

#[test]
fn utf8_helper_writes_into_temporary_directory() {
    let directory = support::temp_directory();
    let path = directory.path().join("config.json");
    support::write_utf8(&path, "配置").unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "配置");
}
