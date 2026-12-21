# Changelog

Previous records remain in [`CHANGELOG.new.md`](CHANGELOG.new.md) and
[`CHANGELOG.old.md`](CHANGELOG.old.md).

## [Unreleased]

### เพิ่ม

- **เทียบความสามารถกับ WordCraft:** เพิ่มเครื่องมือจัดย่อหน้า 9 แบบ, ตั้งค่าเริ่มต้นตัวอักษร/ย่อหน้า/หน้ากระดาษ/สไตล์และรีเซ็ต, ปรับขนาดฟอนต์ของสไตล์, รายการเลขหลายระดับ, เทมเพลตส่วนตัว, นำทางและพิมพ์ระเบียนจดหมายเวียน, ยอมรับ/ปฏิเสธการแก้ไขแล้วข้ามไปถัดไป, ลบประโยคก่อนเคอร์เซอร์, ภาษาเริ่มต้นสำหรับเอกสารใหม่, สีเส้นใต้, วางตารางซ้อน, ลบช่วงรอบเคอร์เซอร์สมการ และบันทึกไฟล์ที่ฝังในเอกสาร พร้อมเพิ่มตัวควบคุมที่เข้ากับริบบอนเดิมและชื่อคำสั่งที่เข้ากันได้โดยไม่เปลี่ยนโมเดลเอกสาร; ความสามารถที่ยังต้องใช้ส่วนขยายโมเดล/เรนเดอร์หรือบริการเพิ่มเติมระบุไว้ใน `docs/gaps.md`. ตรวจ `git diff --check`; ไม่ได้รันชุดทดสอบหรือ build เพราะ environment นี้ไม่มี Cargo

- **Windows x64 Release:** เพิ่ม `.github/workflows/release for windows x64.yml` โดยอ้างอิง workflow Linux และเรียก `build-windows-x64.yml` เพื่อเผยแพร่ MSI ที่ไม่มีลายเซ็นและ portable ZIP พร้อมตรวจไฟล์ทั้งคู่, commit, เวอร์ชัน และ checksum ก่อนเผยแพร่ หาก tag/Release มีอยู่จะย้าย tag และสร้าง Release ใหม่โดยลบไฟล์แนบเดิมทั้งหมดรวมแพลตฟอร์มอื่น การแทนที่ไม่เป็น atomic; การติดตั้งและไฟล์ `.docx` เดิมรวมภาษาไทยใช้พฤติกรรมเดิม ตรวจด้วย `DOC4ME_RELEASE_WORKFLOW='release for windows x64.yml' ruby tools/test_linux_release.rb` (18 ผ่าน), เทสต์ Linux เดิม (15 ผ่าน), `python3 tools/test_release_notes.py` (6 ผ่าน), `actionlint -shellcheck=` ทั้งสอง workflow, ตรวจ YAML, `bash -n` และ `git diff --check` ผ่าน; `cargo xtask ci` ผ่าน fmt แต่หมดเวลาระหว่าง clippy และยังไม่ได้ build หรือเผยแพร่จริงบน Windows

### เปลี่ยนแปลง

- **Build workflows:** ปรับ workflow build ทั้งหกแพลตฟอร์มให้เรียกซ้ำได้จากทุก event ของ caller และให้ทุก workflow รวม Pages รองรับ `disable-cache` เมื่อเรียกซ้ำ; macOS และ Windows ARM64 รับค่า OAuth จาก caller ได้เช่นเดียวกับ desktop อื่น โดยรับ secret เฉพาะเมื่อส่งมาอย่างชัดเจน และทุก desktop ตรวจว่า OAuth client ID และ secret ไม่มีขึ้นบรรทัดใหม่ก่อนส่งให้ build รูปแบบแพ็กเกจและเงื่อนไขเผยแพร่ Pages ไม่เปลี่ยน ดูรายละเอียดใน `docs/releasing.md` และตรวจสัญญา workflow ด้วย `ruby tools/test_build_workflows.rb` ยังไม่ได้รัน build บน GitHub Actions จริง

- **Linux และ Windows x64 Release:** ข้ามการสร้าง release note เมื่อไฟล์หรือเนื้อหาของรุ่นที่เผยแพร่ไม่มีหรือว่าง และเผยแพร่แพ็กเกจต่อโดยไม่มีข้อความ release note; หากมี note ยังคงตรวจ README และข้อผิดพลาดอื่นตามเดิม ไม่กระทบแพ็กเกจหรือไฟล์เอกสาร ตรวจด้วยเทสต์ release notes และ workflow ทั้งสองแพลตฟอร์ม; `cargo xtask ci` แบบ offline หยุดเพราะไม่มี dependency `craft-print` ใน cache ยังไม่ได้เผยแพร่จริงบน GitHub
- **Linux Release:** `.github/workflows/Release for Linux.yml` ย้าย tag เดิมไปยัง commit ที่ build และลบ Release เดิมก่อนสร้างใหม่ ไม่ว่าจะมีอยู่ก่อนหรือเกิดระหว่าง build เพื่อให้เผยแพร่เวอร์ชันซ้ำได้ ไฟล์แนบเดิมทั้งหมดรวมแพ็กเกจแพลตฟอร์มอื่นจะถูกลบ การแทนที่ไม่เป็น atomic หากสิทธิ์ กฎป้องกัน หรือเครือข่ายขัดข้องอาจต้องตรวจและรันใหม่; รายละเอียดอยู่ใน `docs/releasing.md` ไม่มีการเปลี่ยนรูปแบบ `.docx` การติดตั้ง หรือภาษาไทย ตรวจสอบด้วย `ruby tools/test_linux_release.rb` (10 ผ่าน), `python3 tools/test_release_notes.py` (6 ผ่าน), การตรวจ YAML และ `bash -n` และ `git diff --check` ผ่าน; `cargo xtask ci` ผ่าน fmt แต่หมดเวลาระหว่าง clippy เครื่องยังขาด ALSA/xkbcommon development files และ wasm target; ยังไม่ได้ทดสอบเผยแพร่จริงบน GitHub
