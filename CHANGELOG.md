# Changelog

Previous records remain in [`CHANGELOG.new.md`](CHANGELOG.new.md) and
[`CHANGELOG.old.md`](CHANGELOG.old.md).

## [Unreleased]

### เปลี่ยนแปลง

- **Linux Release:** `.github/workflows/Release for Linux.yml` ย้าย tag เดิมไปยัง commit ที่ build และลบ Release เดิมก่อนสร้างใหม่ ไม่ว่าจะมีอยู่ก่อนหรือเกิดระหว่าง build เพื่อให้เผยแพร่เวอร์ชันซ้ำได้ ไฟล์แนบเดิมทั้งหมดรวมแพ็กเกจแพลตฟอร์มอื่นจะถูกลบ การแทนที่ไม่เป็น atomic หากสิทธิ์ กฎป้องกัน หรือเครือข่ายขัดข้องอาจต้องตรวจและรันใหม่; รายละเอียดอยู่ใน `docs/releasing.md` ไม่มีการเปลี่ยนรูปแบบ `.docx` การติดตั้ง หรือภาษาไทย ตรวจสอบด้วย `ruby tools/test_linux_release.rb` (10 ผ่าน), `python3 tools/test_release_notes.py` (6 ผ่าน), การตรวจ YAML และ `bash -n` และ `git diff --check` ผ่าน; `cargo xtask ci` ผ่าน fmt แต่หมดเวลาระหว่าง clippy เครื่องยังขาด ALSA/xkbcommon development files และ wasm target; ยังไม่ได้ทดสอบเผยแพร่จริงบน GitHub
