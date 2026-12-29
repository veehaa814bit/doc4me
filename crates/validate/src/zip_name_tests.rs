use super::*;
#[path = "../tests/common/raw_zip.rs"]
mod raw_zip;
use raw_zip::{Record, build};

/// H6-P12: the independent ZIP reader is the oracle for every decoding branch.
#[test]
fn h6_p12_decoder_matches_zip_file_name() {
    let mut records = vec![
        Record::new(b"f\x80.xml", 0, b""),
        Record::new(b"f\x81.xml", 0, b""),
        Record::new("fü.xml", 0x800, b""),
        Record::new(b"f\xff\xff.xml", 0x800, b""),
        Record::new("f�.xml", 0x800, b""),
        Record::new(b"a", 0, b"").unicode(1, b"a", "α".as_bytes()),
        Record::new(b"a", 0, b"").unicode(7, b"a", "β".as_bytes()),
        Record::new("é", 0x800, b"").unicode(1, "é".as_bytes(), "γ".as_bytes()),
        Record::new(b"a", 0, b"").unicode(1, b"a", b"b").unicode(7, b"b", "δ".as_bytes()),
    ];
    // Pin the entire CP437 table, including ASCII/control bytes and its box-drawing range.
    records.extend((0u8..=255).map(|b| Record::new([b], 0, b"")));
    for record in records {
        let bytes = build(std::slice::from_ref(&record));
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let file = archive.by_index(0).unwrap();
        assert_eq!(decode_zip_name(reader_name(&record.name, &record.extra)), file.name().unwrap());
    }
    assert_eq!(name_crc32(b"123456789"), 0xcbf43926);
}

/// A Unicode Path field for other bytes, or that is not UTF-8, is not the name (APPNOTE 4.6.9).
#[test]
fn unicode_path_with_bad_crc_or_utf8_is_ignored_like_zip() {
    let mut bad_crc = Record::new(b"a", 0, b"").unicode(1, b"a", b"b");
    bad_crc.extra[5] ^= 1;
    for r in [bad_crc, Record::new(b"a", 0, b"").unicode(1, b"a", b"\xff")] {
        assert_eq!(decode_zip_name(reader_name(&r.name, &r.extra)), "a");
        let archive = zip::ZipArchive::new(Cursor::new(build(&[r]))).unwrap();
        assert_eq!(archive.name_for_index(0).unwrap().unwrap(), "a");
    }
}

#[test]
fn directory_count_residual_is_signed_and_ignores_truncation() {
    assert_eq!(directory_residual(6, 4, 2, false), Some(0));
    assert_eq!(directory_residual(7, 4, 2, false), Some(1));
    assert_eq!(directory_residual(5, 4, 2, false), Some(-1));
    assert_eq!(directory_residual(7, 4, 2, true), None);
    assert_eq!(directory_residual(5, 4, 2, true), None);
}

/// The central record parser keeps, and refuses, the records the reader does, with the same local
/// offsets, sizes and names, whatever their extra fields hold.
#[test]
fn central_records_are_accepted_as_the_reader_does() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 24) as usize % n
    };
    let tags = [0x0001u16, 0x000a, 0x5455, 0x6375, 0x7075, 0x9901, 0xa11e, 0xd935, 0xcafe, 0x0000];
    let mut kept = 0usize;
    for round in 0..6000 {
        let mut extra = Vec::new();
        for _ in 0..next(3) + 1 {
            let tag = tags[next(tags.len())];
            let len = [0, 1, 2, 4, 5, 7, 8, 9, 13, 16, 24, 28, 32][next(13)];
            let mut field: Vec<u8> = (0..len).map(|_| if next(3) == 0 { next(256) as u8 } else { 0 }).collect();
            // Some of them sound.
            if tag == 0x7075 && len > 5 && next(2) == 0 {
                field[1..5].copy_from_slice(&name_crc32(b"a").to_le_bytes());
                field[5..].fill(b'n');
            }
            if tag == 0x000a && len == 32 && next(2) == 0 {
                field[4..8].copy_from_slice(&[1, 0, 24, 0]);
            }
            extra.extend(tag.to_le_bytes());
            extra.extend((len as u16).to_le_bytes());
            extra.extend(field);
        }
        if next(3) == 0 {
            extra.truncate(next(extra.len()));
        }
        let mut bytes = build(&[Record { extra: extra.clone(), ..Record::new(b"a", 0, b"body") }]);
        let directory = 30 + 1 + extra.len() + 4;
        for field in [20, 24, 42] {
            if next(3) == 0 {
                bytes[directory + field..directory + field + 4].fill(0xFF);
            }
        }
        let header = bytes[directory..directory + 46].to_vec();
        let ours = reader_accepts_central_record(&header, &extra);
        let theirs = zip::ZipArchive::new(Cursor::new(bytes)).ok();
        // (The reader also refuses an offset it can't add the directory's to.)
        let ours = ours.filter(|(local, _)| local.checked_add(directory as u64).is_some());
        assert_eq!(ours.is_some(), theirs.is_some(), "round {round}: {header:?} {extra:?}");
        if let (Some((local, compressed)), Some(archive)) = (ours, theirs) {
            let entry = archive.by_index_data(0).unwrap();
            assert_eq!((local, compressed), (entry.header_start(), entry.compressed_size()), "round {round}: {header:?} {extra:?}");
            assert_eq!(reader_name(b"a", &extra), archive.file_names_raw().next().unwrap(), "round {round}: {extra:?}");
            kept += 1;
        }
    }
    assert!((1000..5000).contains(&kept), "both kinds were tried: {kept}");
}

/// Two stored names that decode to one are one part, listed twice.
#[test]
fn names_that_decode_alike_are_one_part() {
    let bytes = build(&[Record::new("dü", 0x800, b"1"), Record::new(b"d\x81", 0, b"2"), Record::new(b"e", 0, b"3")]);
    let archive = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    assert_eq!(archive.len(), 3);
    assert_eq!(last_of_name(&archive), [false, true, true]);
}
