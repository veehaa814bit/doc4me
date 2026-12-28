//! Typed OpenDocument cells: dates, times and durations as ISO 8601 text.

use super::*;
/// An `.ods` package whose body is `tables` (`table:table` elements).
fn spreadsheet(tables: &str) -> Result<Vec<u8>, craft_odf::Error> {
    let content = format!(
        r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></office:document-content>"#
    );
    let mut w = craft_odf::PackageWriter::new(craft_odf::mime::SPREADSHEET);
    w.file("content.xml", "text/xml", content.as_bytes());
    w.finish()
}

#[test]
fn ods_cells_read_their_typed_values() {
    let book = spreadsheet(
        r#"<table:table table:name="Guests">
          <table:table-row><table:table-cell office:value-type="string"><text:p>Name</text:p></table:table-cell><table:table-cell table:number-columns-repeated="2"/><table:table-cell office:value-type="string"><text:p>When</text:p></table:table-cell><table:table-cell office:value-type="string" table:number-columns-repeated="2"><text:p>Tag</text:p></table:table-cell></table:table-row>
          <table:table-row table:number-rows-repeated="2"><table:table-cell office:value-type="string" table:number-columns-spanned="2"><text:p>Ada<text:s text:c="2"/>L</text:p><text:p>x</text:p><office:annotation><text:p>note</text:p></office:annotation></table:table-cell><table:covered-table-cell office:value-type="string"><text:p>hidden</text:p></table:covered-table-cell><table:table-cell office:value-type="float" office:value="3.50"><text:p>3,5</text:p></table:table-cell><table:table-cell office:value-type="date" office:date-value="2024-03-05T00:00:00"><text:p>05/03/24</text:p></table:table-cell><table:table-cell office:value-type="boolean" office:boolean-value="false"><text:p>NO</text:p></table:table-cell><table:table-cell office:value-type="time" office:time-value="PT13H45M00S"><text:p>01:45 PM</text:p></table:table-cell></table:table-row>
          <table:table-row><table:table-cell office:value-type="date" office:date-value="2024-03-05T13:45:30"><text:p>Tue</text:p></table:table-cell><table:table-cell office:value-type="date" office:date-value="not a date"><text:p>someday</text:p></table:table-cell><table:table-cell office:value-type="percentage" office:value="0.25"><text:p>25%</text:p></table:table-cell><table:table-cell office:value-type="currency" office:value="9"/></table:table-row>
        </table:table>"#,
    )
    .unwrap();
    let (_, rows) = read_rows(&book, Pick::Name("Guests")).unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], ["Name", "", "", "When", "Tag", "Tag"]);
    assert_eq!(rows[1], ["Ada  L\nx", "", "3.5", "2024-03-05", "FALSE", "13:45"]);
    assert_eq!(rows[1], rows[2]);
    assert_eq!(rows[3], ["2024-03-05 13:45:30", "someday", "25%", "9"]);
}

#[test]
fn an_ods_date_with_two_zones_reads_its_text() {
    let book = spreadsheet(
        r#"<table:table table:name="Dates">
          <table:table-row><table:table-cell office:value-type="date" office:date-value="2024-03-05T13:45:00+02:00Z"><text:p>offset then Z</text:p></table:table-cell><table:table-cell office:value-type="date" office:date-value="2024-03-05T13:45:00Z+02:00"><text:p>Z then offset</text:p></table:table-cell><table:table-cell office:value-type="date" office:date-value="2024-03-05T13:45:00+02:00"><text:p>one zone</text:p></table:table-cell></table:table-row>
        </table:table>"#,
    )
    .unwrap();
    let (_, rows) = read_rows(&book, Pick::Name("Dates")).unwrap();
    assert_eq!(rows, [["offset then Z", "Z then offset", "2024-03-05 13:45"]]);
}

#[test]
fn ods_dates_and_durations() {
    assert_eq!(iso_time("PT1H59M59.6S").as_deref(), Some("01:59:59.6"));
    assert_eq!(iso_time("PT0.25S").as_deref(), Some("00:00:00.25"));
    assert_eq!(iso_time("PT59M60.50S").as_deref(), Some("01:00:00.5"));
    assert_eq!(iso_time("PT0H0M59S").as_deref(), Some("00:00:59"));
    assert_eq!(iso_time("PT1H2M3S").as_deref(), Some("01:02:03"));
    assert_eq!(iso_time("PT1.S"), None);
    assert_eq!(iso_time("P1000000000000000000D"), None);
}

#[test]
fn a_clock_time_keeps_its_seconds_fraction_as_written() {
    assert_eq!(iso_datetime("2024-03-05T00:00:00.0000000001").as_deref(), Some("2024-03-05 00:00:00.0000000001"));
    assert_eq!(iso_datetime("2024-03-05T13:45:30.1234567891Z").as_deref(), Some("2024-03-05 13:45:30.1234567891"));
    assert_eq!(iso_datetime("2024-03-05T13:45:30.500+02:00").as_deref(), Some("2024-03-05 13:45:30.5"));
    assert_eq!(iso_datetime("2024-03-05T00:00:00.000").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_time("13:45:00.1234567891").as_deref(), Some("13:45:00.1234567891"));
    assert_eq!(iso_time("PT13H45M0.1234567891S").as_deref(), Some("13:45:00.1234567891"));
    assert_eq!(iso_time("13:45:00."), None);
    assert_eq!(iso_time("13:45:00.5x"), None);
    assert_eq!(iso_time("13:45.5"), None);
    assert_eq!(iso_time("23:59:60.5"), None);
    assert_eq!(iso_time("13:   45.5"), None);
    assert_eq!(iso_time("1:45:30.5").as_deref(), Some("01:45:30.5"));
}

#[test]
fn a_typed_ods_value_keeps_to_the_cell_limit() {
    let long = format!("2024-03-05T13:45:30.{}", "1".repeat(MAX_CELL_CHARS));
    let book = spreadsheet(&format!(
        r#"<table:table table:name="Long"><table:table-row><table:table-cell office:value-type="date" office:date-value="{long}"><text:p>x</text:p></table:table-cell></table:table-row></table:table>"#
    ))
    .unwrap();
    let (_, rows) = read_rows(&book, Pick::Name("Long")).unwrap();
    assert_eq!(rows[0][0].chars().count(), MAX_CELL_CHARS);
}

#[test]
fn a_date_alone_drops_its_zone() {
    assert_eq!(iso_datetime("2024-03-05Z").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_datetime("2024-03-05+02:00").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_datetime("2024-03-05-05:00").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_datetime("2024-03-05+02:99"), None);
}

#[test]
fn a_zone_is_at_most_fourteen_hours() {
    assert_eq!(iso_datetime("2024-03-05+14:00").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_datetime("2024-03-05-14:00").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_datetime("2024-03-05+14:01"), None);
    assert_eq!(iso_datetime("2024-03-05-15:00"), None);
    assert_eq!(iso_datetime("2024-03-05T13:45:00+14:00").as_deref(), Some("2024-03-05 13:45"));
    assert_eq!(iso_datetime("2024-03-05T13:45:00+14:01"), None);
    assert_eq!(iso_time("13:45:00-15:00"), None);
}

#[test]
fn a_zone_is_z_or_an_offset_not_both() {
    assert_eq!(iso_datetime("2024-03-05T13:45:00+02:00Z"), None);
    assert_eq!(iso_datetime("2024-03-05T13:45:00Z+02:00"), None);
    assert_eq!(iso_datetime("2024-03-05+02:00Z"), None);
    assert_eq!(iso_datetime("2024-03-05Z+02:00"), None);
    assert_eq!(iso_time("13:45:00+02:00Z"), None);
    assert_eq!(iso_time("13:45:00Z+02:00"), None);
    assert_eq!(iso_datetime("2024-03-05T13:45:00Z").as_deref(), Some("2024-03-05 13:45"));
    assert_eq!(iso_datetime("2024-03-05T13:45:00-05:00").as_deref(), Some("2024-03-05 13:45"));
    assert_eq!(iso_time("13:45:00+02:00").as_deref(), Some("13:45"));
}

#[test]
fn a_zone_offset_has_two_digit_hours_and_minutes() {
    assert_eq!(iso_datetime("2024-03-05T13:45:00+2:00"), None);
    assert_eq!(iso_datetime("2024-03-05T13:45:00+ 2:00"), None);
    assert_eq!(iso_time("13:45:00-5:00"), None);
}

#[test]
fn a_leap_second_is_not_a_time() {
    assert_eq!(iso_datetime("2024-03-05T23:59:60Z"), None);
    assert_eq!(iso_time("23:59:60"), None);
}

#[test]
fn a_duration_with_t_needs_a_time() {
    assert_eq!(iso_time("P1DT"), None);
    assert_eq!(iso_time("P0DT"), None);
    assert_eq!(iso_time("P1D").as_deref(), Some("24:00"));
    assert_eq!(iso_time("PT.S"), None);
    assert_eq!(iso_time("13:45:00Z").as_deref(), Some("13:45"));
    assert_eq!(iso_time("-PT1H").as_deref(), Some("-01:00"));
    assert_eq!(iso_time("P2DT1H30M").as_deref(), Some("49:30"));
    assert_eq!(iso_time("P1D").as_deref(), Some("24:00"));
    assert_eq!(iso_time("P1Y2M"), None);
    assert_eq!(iso_time("PT"), None);
    assert_eq!(iso_time("PT5"), None);
    assert_eq!(iso_time("PT1H2H"), None);
    assert_eq!(iso_time("PT1S2H"), None);
    assert_eq!(iso_datetime("2024-03-05T"), None);
    assert_eq!(iso_datetime("2024-03-05T00:00:00.500").as_deref(), Some("2024-03-05 00:00:00.5"));
    assert_eq!(iso_time("00:00:00.250").as_deref(), Some("00:00:00.25"));
    assert_eq!(iso_time("25:00"), None);
    assert_eq!(iso_datetime("2024-03-05T00:00:00.000").as_deref(), Some("2024-03-05"));
    assert_eq!(iso_datetime("2024-03-05T13:45:30+02:00").as_deref(), Some("2024-03-05 13:45:30"));
    assert_eq!(iso_datetime("2024-13-05"), None);
    assert_eq!(iso_datetime("2023-02-29"), None);
    assert_eq!(iso_datetime("2024-03-05junk"), None);
    assert_eq!(iso_datetime("2024-03-05T13:99"), None);
}
