# Changelog

Previous records remain in [`CHANGELOG.new.md`](CHANGELOG.new.md) and
[`CHANGELOG.old.md`](CHANGELOG.old.md).

## [Unreleased]

### เพิ่ม

- **Windows x64 Release:** เพิ่ม `.github/workflows/release for windows x64.yml` โดยอ้างอิง workflow Linux และเรียก `build-windows-x64.yml` เพื่อเผยแพร่ MSI ที่ไม่มีลายเซ็นและ portable ZIP พร้อมตรวจไฟล์ทั้งคู่, commit, เวอร์ชัน และ checksum ก่อนเผยแพร่ หาก tag/Release มีอยู่จะย้าย tag และสร้าง Release ใหม่โดยลบไฟล์แนบเดิมทั้งหมดรวมแพลตฟอร์มอื่น การแทนที่ไม่เป็น atomic; การติดตั้งและไฟล์ `.docx` เดิมรวมภาษาไทยใช้พฤติกรรมเดิม ตรวจด้วย `DOC4ME_RELEASE_WORKFLOW='release for windows x64.yml' ruby tools/test_linux_release.rb` (18 ผ่าน), เทสต์ Linux เดิม (15 ผ่าน), `python3 tools/test_release_notes.py` (6 ผ่าน), `actionlint -shellcheck=` ทั้งสอง workflow, ตรวจ YAML, `bash -n` และ `git diff --check` ผ่าน; `cargo xtask ci` ผ่าน fmt แต่หมดเวลาระหว่าง clippy และยังไม่ได้ build หรือเผยแพร่จริงบน Windows

### เปลี่ยนแปลง

- **Linux และ Windows x64 Release:** ข้ามการสร้าง release note เมื่อไฟล์หรือเนื้อหาของรุ่นที่เผยแพร่ไม่มีหรือว่าง และเผยแพร่แพ็กเกจต่อโดยไม่มีข้อความ release note; หากมี note ยังคงตรวจ README และข้อผิดพลาดอื่นตามเดิม ไม่กระทบแพ็กเกจหรือไฟล์เอกสาร ตรวจด้วยเทสต์ release notes และ workflow ทั้งสองแพลตฟอร์ม; `cargo xtask ci` แบบ offline หยุดเพราะไม่มี dependency `craft-print` ใน cache ยังไม่ได้เผยแพร่จริงบน GitHub
- **Linux Release:** `.github/workflows/Release for Linux.yml` ย้าย tag เดิมไปยัง commit ที่ build และลบ Release เดิมก่อนสร้างใหม่ ไม่ว่าจะมีอยู่ก่อนหรือเกิดระหว่าง build เพื่อให้เผยแพร่เวอร์ชันซ้ำได้ ไฟล์แนบเดิมทั้งหมดรวมแพ็กเกจแพลตฟอร์มอื่นจะถูกลบ การแทนที่ไม่เป็น atomic หากสิทธิ์ กฎป้องกัน หรือเครือข่ายขัดข้องอาจต้องตรวจและรันใหม่; รายละเอียดอยู่ใน `docs/releasing.md` ไม่มีการเปลี่ยนรูปแบบ `.docx` การติดตั้ง หรือภาษาไทย ตรวจสอบด้วย `ruby tools/test_linux_release.rb` (10 ผ่าน), `python3 tools/test_release_notes.py` (6 ผ่าน), การตรวจ YAML และ `bash -n` และ `git diff --check` ผ่าน; `cargo xtask ci` ผ่าน fmt แต่หมดเวลาระหว่าง clippy เครื่องยังขาด ALSA/xkbcommon development files และ wasm target; ยังไม่ได้ทดสอบเผยแพร่จริงบน GitHub
