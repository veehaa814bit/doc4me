# ตรวจความครบถ้วนของการพอร์ต WordCraft เข้า Doc4Me

**ข้อสรุป** พอร์ตยังไม่ครบ ตารางงานด้านล่างสรุปช่องว่างที่ยืนยันจากซอร์สหรือการรันจริง ภาคผนวกจัดรายการสัญญาคำสั่งที่ต่างกันไว้ครบตามผลสแกน 149 รายการ เพื่อใช้ไล่ยืนยันและปิดงานทีละรายการ

| โปรเจกต์ | Snapshot ที่ตรวจ |
|---|---|
| Doc4Me | [`9007fa7173`](https://github.com/veevie55/doc4me/commit/9007fa7173ebd904e37a975f961cceb72bb2be48) |
| WordCraft | [`90587517ca`](https://github.com/storytold/wordcraft/commit/90587517caf77d831da8c2d2781c733000e581c6) |

## สถานะรอบพอร์ตบนฐาน `16075fd`

**ผลตรวจรอบล่าสุด** commit `f839596` ขึ้น `main` แล้ว ตรวจ `cargo xtask ci` ผ่านทั้ง 6 ขั้น เทสต์ผ่าน 2,918 กรณีและข้าม 1 กรณีตามที่ชุดทดสอบกำหนด ตรวจ `cargo build --workspace --locked` สำเร็จ งานตรวจเทียบที่เหลืออยู่ในตารางด้านล่าง [บันทึก CI](./scratch/doc4me-parity-clean-ci.log) · [บันทึก build](./scratch/doc4me-parity-clean-build.log)

ตารางนี้อัปเดตงานจากรายงานเดิม การเทียบรายการสัญญาทั้ง 149 รายการ กลุ่มตรวจเพิ่มเติม 7 กลุ่ม และชื่อคำสั่ง UI ที่ยังเหลือเป็นงานตรวจรับแยกต่างหาก

| ลำดับ | สิ่งที่เพิ่มใน Doc4Me | งานที่ยังเปิด |
|---|---|---|
| 1–2 | ปากกาไฮไลต์ข้อความต่อเนื่องผ่าน Home/KeyTip และ Escape คำสั่งไฮไลต์จำสีล่าสุดและสลับสีในช่วงที่มีสีนั้น | ปิดแล้ว 2026-12-25 ยังต้องลองกับเมาส์และทัชแพดจริงบน Windows, macOS และ Wayland |
| 3 | HTML `<mark>` เก็บเป็น highlight พร้อมแยก CSS shading และคงสีในพาเล็ต | ปิดแล้ว 2026-12-25 |
| 4 | Fit One Page เก็บค่าก่อนย่อและคืนขีดจำกัดของฟอนต์หรือระยะห่างแยกกันเมื่อรูปแบบกลับมาเหมือนเดิม | ปิดแล้ว 2026-12-25 |
| 5 | Strict PDF นับภาพนำเข้าที่เกินรายการตัวอย่าง แยกธงภาพและ glyph และแจ้งรูปแบบภาพที่ไม่รองรับ | ปิดแล้ว 2026-12-25 |
| 6 | แสดงความคืบหน้าดาวน์โหลดเป็นไบต์ ข้อผิดพลาดรายภาษา provenance และขอตรวจ index ที่ตรึงไว้ใหม่ผ่าน Online Services | ปิดแล้ว 2026-12-25 |
| 7 | Split Cells รองรับจำนวนแถวและ mergeFirst แปลงข้อความหรือตารางด้วยตัวคั่นย่อหน้าหรือ Unicode กำหนดจำนวนคอลัมน์หรือ AutoFit และแปลงเฉพาะแถวที่เลือก | ปิดแล้ว 2026-12-25 |
| 8 | Columns รองรับ scope selection ใช้ continuous section breaks และจำขอบเขตหลังเปิด DOCX | ปิดแล้ว 2026-12-25 |
| 9 | `edit.goto pageBy` ใช้ตำแหน่ง caret ใน print layout และคงไวยากรณ์ Go To เดิม | ปิดแล้ว 2026-12-25 |
| 10 | Quick Parts และ AutoText รองรับขอบเขต document เก็บข้อมูลคลิปบอร์ดแบบ DOCX ภายในไฟล์และอ่านกลับด้วยกลไกเดิมของ Doc4Me | ปิดแล้ว 2026-12-25 |
| 11 | ค้นพบ `view.interfaceTheme` จากรายการคำสั่งของหน้าต่างและ MCP ที่เชื่อมหน้าต่าง | ตรวจ Windows, macOS และการเปลี่ยนธีมระบบขณะเปิดแอป |
| 12 | ยืนยันการ reclaim รุ่นสำรองเก่าของ Recovery เมื่อมีรุ่นใหม่ที่อ่านได้และรายการไม่ได้อยู่ในการใช้งาน | ปิดแล้ว 2026-12-25 ด้วยการย้ายรุ่นก่อนไว้ข้างไฟล์ ยังต้องทดสอบบน SMB จริง |

คำสั่ง UI ที่เพิ่มจากรายการตรวจเพิ่มเติมได้แก่ `ui.contextMenu`, `ui.quickAccessToolbar`, `ui.resetInterfaceSize` และ `ui.printPage` โดย Print Preview รอบนี้ครอบคลุมหน้า ซูม และตัวกรองช่วงเดิมของ Doc4Me การยกเลิกงานก่อนเข้า spooler เพิ่มแล้วในรอบ 2026-12-25

## สถานะรอบวันที่ 2026-12-25

`cargo test --workspace` แบบแยกรันทีละไบนารี ผ่าน 3,819 กรณี ล้มเหลว 0 ข้าม 3; `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo xtask assets` (255 ไฟล์), `cargo xtask layers` (21 crates) และ `cargo xtask wasm` ผ่านทั้งหมดบน Linux ยังไม่ได้ทดสอบบน Windows, macOS, Wayland, SMB หรือเครื่องพิมพ์จริง

- **สัญญา 149 รายการ:** เทียบชื่อพารามิเตอร์ที่ประกาศกับซอร์ส WordCraft snapshot เดิมทุก ID สถานะอยู่ใต้หัวข้อของแต่ละคำสั่ง การเทียบชื่อไม่ได้ยืนยันพฤติกรรมทุกกรณี พฤติกรรมที่มีเทสต์อยู่ใน `crates/engine/tests/wordcraft_parity.rs`
- **คำสั่ง UI:** เพิ่มครบทั้ง 20 ชื่อ ตรวจด้วยเทสต์ใน `crates/ui-egui/src/ui_commands.rs` `ui.discord` ตอบข้อผิดพลาดเพราะ Doc4Me ไม่มีชุมชน Discord
- **Retained save backups (ลำดับ 12):** การบันทึกที่ถูกปฏิเสธการแทนไฟล์จะย้ายรุ่นก่อนไว้ข้างไฟล์และคืนได้ Doc4Me ไม่เขียนทับไฟล์ในที่เดิมแบบ WordCraft เพราะไฟดับระหว่างเขียนอาจทำให้เสียทั้งสองรุ่น
- **กลุ่มเทียบเพิ่มเติม 7 กลุ่ม:**

  | กลุ่ม | สถานะ |
  |---|---|
  | เปรียบเทียบเอกสาร | พอร์ตแล้ว: ฟิลด์ยังอัปเดตได้ โค้ดที่เปลี่ยนไม่สร้าง revision ปลอม และรูปข้างข้อความที่แก้ยังอยู่ |
  | Header/Footer และการเชื่อม section | พอร์ตแล้ว: การเข้า header หรือ footer ที่มีอยู่ไม่ทำให้เอกสารค้างบันทึก และตรวจ Link to Previous แยกตาม section แล้ว วัตถุและตารางลอยใน header หรือ footer แบบเก่าดันเนื้อความให้หลบตามที่ WordCraft ทำ |
  | Comments, Ribbon, Styles และ zoom | พอร์ตแล้ว: พิมพ์ต่อได้หลังคลิกแท็บ Ribbon และแถบสถานะตามค่า zoom ทันที Doc4Me มี Ribbon เฉพาะหน้าต่างหลัก จึงไม่มีกรณี focus ข้ามหน้าต่างลูกแบบ WordCraft |
  | รายการล่าสุดและ preference ข้าม process | พอร์ตแล้ว: รวมค่าของทุกโปรเซส การล้างไม่ดึงรายการเก่ากลับ |
  | Layout และการวัด | พอร์ต Keep with next แล้วพร้อมเทสต์ 11 กรณีจาก WordCraft Helvetica ใช้ความสูงบรรทัดเท่า Arial ทุกแพลตฟอร์มตามค่าของ Word บน Windows ซึ่งต่างจาก WordCraft โดยตั้งใจ Doc4Me ไม่มีรอบวัดขนาดหน้าต่างผ่าน canvas จึงไม่มีบั๊กการวัดที่ WordCraft แก้ |
  | Windows, การเข้าถึง และแพลตฟอร์ม | ต้องใช้เครื่องจริง |
  | Repeat และการเลือก | พอร์ตแล้ว: คำสั่งที่ถูกปฏิเสธไม่แทนคำสั่งล่าสุด |
- **Radio group:** พอร์ตแล้ว ปุ่มตัวเลือกเลือกได้ทีละข้อในกลุ่มและไปกลับกับ ODT การบันทึกเป็น Word หรือ RTF ถูกปฏิเสธเหมือน WordCraft และ Export ถามก่อนเขียนสำเนา Word ที่ตัวเลือกเป็นป้ายล็อก
- **ODT:** กล่องข้อความ ข้อความในรูปร่าง และทิศทางขวาไปซ้ายของย่อหน้าและตารางไปกลับได้
- **ODT, RTF, HTML และข้อความล้วน:** พอร์ตแล้ว 2026-12-26 ใช้ไลบรารี craft-libs ชุดเดียวกับ WordCraft เทสต์ formats ที่ยังไม่ผ่าน 3 กรณีตรวจโครงสร้างภายในของ `craft-flow` (`cells_give_their_columns_widths`, `input_newlines…character_references`, `row_groups_in_depth_limited_tables`)
- **ต่างจาก WordCraft โดยตั้งใจ:** ไม่นำเทสต์ `shared_band_*` สามกรณีมาใช้ เพราะ Doc4Me คิดความสูงของเส้นขอบที่ใช้ร่วมกันด้วยแบบจำลองอื่น ผลรวมความสูงของแถวจึงแบ่งคนละแบบ
- **ยังเปิดอยู่:** ดูหัวข้อ "เทียบพฤติกรรมด้วยเทสต์ของ WordCraft" ด้านล่าง ข้อความเดิมที่ว่าไม่มีงานเหลือไม่ถูกต้อง เพราะตอนนั้นเทียบชื่อคำสั่งและพารามิเตอร์ ยังไม่ได้รันเทสต์ของ WordCraft กับ Doc4Me
- **ต้องใช้เครื่องจริง:** Windows, macOS, Wayland, touchpad, SMB, เครื่องพิมพ์ และหน่วยความจำ GPU

### เทียบพฤติกรรมด้วยเทสต์ของ WordCraft

นำเทสต์ในเครื่องยนต์ของ WordCraft snapshot เดิมมารันกับ Doc4Me ผลล่าสุด 2026-12-27 ผ่าน 1,713 ไม่ผ่าน 56 กรณี (รอบ 2026-12-26 ผ่าน 1,327 จาก 1,369 รอบนี้เพิ่มเทสต์ที่เดิมคอมไพล์ไม่ได้) เทสต์ที่พอร์ตมาอยู่ใน `crates/engine/src/parity/` และรันพร้อมเทสต์ปกติ

เทสต์ที่เรียกโครงสร้างภายในซึ่ง Doc4Me ไม่มีไม่ได้รัน เช่น แพ็กภาษา และไม่ได้นำเทสต์ UI ของ WordCraft มารันทั้งชุด

ผลของเทสต์ WordCraft ในชั้นอื่น วัดก่อนแก้การนับคำและการวางวัตถุรอบสุดท้าย เทสต์ที่ไม่ผ่านรวมทั้งกรณีที่ Doc4Me ต่างโดยตั้งใจและช่องว่างจริง ยังไม่ได้คัดแยกทุกกรณี

| ชั้น | ผ่าน | ไม่ผ่าน |
|---|---:|---:|
| engine | 1,713 | 56 |
| layout | 758 | 98 |
| docx | 343 | 20 |
| formats | 65 | 4 |
| doc | 87 | 4 |
| render | 10 | 7 |
| pdf | 60 | 3 |

**ไฟล์ .docx รอบ 2026-12-26:** วัดใหม่หลังพอร์ต `craft-docx` ผ่าน 321 จาก 338 กรณีที่คอมไพล์ได้ ที่ไม่ผ่าน 17 กรณีตรวจแล้วเป็นความต่างที่ตั้งใจหรือเทียบโครงสร้างภายใน: ฟอนต์เริ่มต้น Sarabun และสไตล์ในตัว (3) เครื่องหมายลายน้ำ (3) ชื่อฟิลด์ของการแก้นิยามสไตล์ (2) ขอบการแบ่งช่วงอักษร (2) ชื่อโปรแกรมและคีย์ภายใน (3) ฟอนต์ฝังที่ขึ้นกับการตั้งค่า webSettings ตารางฟอนต์ที่เขียนใหม่ และค่ารอบขอบของหมึกที่หมุน (4) เทสต์ 161 กรณีที่ Doc4Me ยังไม่มีย้ายมาอยู่ใน `crates/docx/tests/parity/`

**คำสั่งที่รายงานเดิมตก:** `view.markdownSource` และ `view.markdownSourceText` ประกาศ ID ผ่านค่าคงที่ การสแกนข้อความจึงไม่พบ พอร์ตแล้ว 2026-12-25 และค้น ID ในซอร์สทุก crate ของ WordCraft ซ้ำแล้วไม่พบคำสั่งอื่นที่ขาด ปุ่ม Undo บนแถบเครื่องมือใช้ไม่ได้ในมุมมองนี้ ให้ใช้ Ctrl+Z ต่างจาก WordCraft

| กลุ่ม | สถานะ |
|---|---|
| พิมพ์ แก้ไข และเลือก | พอร์ตแล้ว รวมการเลือกที่ขยายเป็นทั้งแถวและเซลล์เมื่อเข้าไปในตาราง และการรวมขั้น Undo |
| เคอร์เซอร์ | พอร์ตแล้ว รวมย่อหน้าที่ซ่อนอยู่และสมการหลายชั้น |
| ค้นหาและแทนที่ | พอร์ตแล้ว ข้ามย่อหน้าได้ทั้งแบบอักขระตัวแทนและ regex |
| สไตล์และย่อหน้า | พอร์ตแล้ว รวมสีแบบเลขฐานสิบหกและการปฏิเสธค่าที่ไม่รู้จัก |
| อ้างอิงและ Mailings | พอร์ตแล้ว ยกเว้นคงแผ่นฉลากไว้คู่กับต้นฉบับ |
| ตาราง | พอร์ตแล้ว รวมแบ่งตาราง แปลงด้วยตัวคั่นอื่น เรียงลำดับ และลากเส้นเฉพาะแถว |
| หัวและท้ายกระดาษ | พอร์ตแล้ว เลือกหัวกระดาษของหน้าที่อยู่และกลับตำแหน่งเดิมเมื่อปิด |
| ความคิดเห็นและ Track Changes | พอร์ตแล้ว ครอบคลุมทุกส่วนของเอกสาร และรูปแบบตารางกับส่วน |
| วางและ Format Painter | พอร์ตแล้ว |
| ไฟล์ | พอร์ตแล้ว: เปิดตามเนื้อหา MHT, RTF ที่ติดตามการแก้ไข, ซูมที่บันทึกในไฟล์ และรูป WMF/EMF |

**42 กรณีของเครื่องยนต์ที่ยังไม่ผ่านในรอบ 2026-12-26**

| กลุ่ม | จำนวน | เหตุผล |
|---|---|---|
| Set As Default ที่ไม่ระบุขอบเขต | 7 | Doc4Me มีไฟล์ `Normal.dotx` แล้ว แต่คำสั่งที่ไม่ใส่ `scope` ไม่แตะแม่แบบ ต้องระบุ `new` เทสต์ชุดเดียวกันที่ระบุ `scope` ผ่านหมด |
| ปุ่มลัดเริ่มต้น, การแก้ข้างตัวแบ่งหน้า, เส้นตารางที่แสดงตั้งแต่ต้น | 5 | คงพฤติกรรมเดิมของ Doc4Me |
| ข้อความแจ้ง ชื่อค่า ป้าย และชื่อโปรแกรม | 10 | ผลลัพธ์เทียบเท่า แต่ชื่อค่าหรือข้อความต่างกัน |
| คลิปบอร์ดที่สร้างในชั้นแอป (HTML และ MathML) | 2 | สร้างใน `apps/doc4me` ไม่ใช่ในเครื่องยนต์ |
| ฟอนต์ที่ไม่ได้มากับ Doc4Me และการโหลดฟอนต์ | 4 | เทสต์ต้องใช้ฟอนต์ที่ไม่ได้แจกพร้อมโปรแกรม |
| การกู้คืนที่มาช้า, เลขรุ่นหลังคำสั่งที่ไม่เปลี่ยนอะไร | 3 | Doc4Me เปิดร่างเป็นเอกสารที่สอง และไม่เทียบโครงสร้างภายใน |
| ช่องว่างจริงที่รายงานรอบก่อน | 11 | แก้แล้วเป็นส่วนใหญ่ 2026-12-27 ดูตารางถัดไป ที่ยังต่างคือการขยายการเลือกจากตาราง การแยกคำในผลฟิลด์ และคำอธิบายการแก้สไตล์ |

**พอร์ตเพิ่มในรอบนี้:** ฟอนต์ของสัญลักษณ์ (`w:sym`), `w:ptab`, ขนาดวัตถุแบบสัมพัทธ์, สถานะ `dirty` ของฟิลด์, การจัดแนวตั้งแบบ Justified ของหน้า, ตัดและ Spike ข้ามเซลล์ และวัตถุเหนือบรรทัดแรกที่ถูกดัน

**หลายเอกสารในหน้าต่างเดียว:** พอร์ตแล้ว รวมแผ่นฉลาก จดหมายเวียน และซองที่เปิดเป็นเอกสารที่สอง พร้อมสำเนากู้คืนแยกแต่ละเอกสาร วางเอกสารสองไฟล์คู่กันในหน้าต่างเดียวและเปิดหน้าต่างใหม่ได้แล้ว

**โครงสร้างที่พอร์ตเพิ่ม 2026-12-26:** การติดตามการผสานเซลล์ (`w:cellMerge`) และการแก้นิยามสไตล์ (`w:pPrChange`/`w:rPrChange` ใน `styles.xml`) และการแบ่งข้อความของกล่องที่เชื่อมกันตามขนาดที่วาดจริง เทสต์ของ WordCraft สำหรับส่วนเหล่านี้ที่นำมารันคือ 12 กรณีในเครื่องยนต์และ 4 กรณีใน layout ผ่านทั้งหมด (การบีบเลขการแก้ไขพอร์ตเพิ่มเมื่อ 2026-12-27)

**รูปวาดและหน้ากระดาษที่พอร์ตเพิ่ม 2026-12-26:** หัวลูกศรทุกแบบและขนาด, รูปร่างเพิ่ม 6 แบบ, รูปหลังหน้ากระดาษ, การปรับแสงของรูป, เส้นคั่นแนวนอน (`o:hr`), สันปกด้านบน, คำอธิบายของลิงก์, การขึ้นบรรทัดใต้วัตถุ, ผู้แต่งที่เป็นหน่วยงานและผู้แปล, เส้นใต้แบบหนาและยาว, การไล่สีของเส้นขอบและ VML และการซ่อนข้อผิดพลาดเฉพาะเอกสาร

**การจัดหน้ารอบ 2026-12-26:** เทสต์ layout ของ WordCraft ผ่านเพิ่มจาก 431 เป็น 582 จาก 744 กรณี ครอบคลุมคอลัมน์ ความกว้างตาราง คำบรรยายกับตาราง เซลล์ผสานข้ามหน้า กรอบย่อหน้า วัตถุในหัวกระดาษ และการต่ออักษรอาหรับ พอร์ตเทสต์ 26 กรณีไว้ใน `crates/layout/src/tests_flow.rs` ที่เหลือ 162 กรณีรวมทั้งความต่างที่ตั้งใจ (ฟอนต์ที่ไม่ได้รวมมา ค่าเริ่มต้น กฎที่ปรับเทียบกับ PDF ของ Word) และช่องว่างจริงที่ระบุใน `CHANGELOG.md`

**กราฟ ธีม และแถวที่ติดตาม 2026-12-26:** พอร์ตตัวอ่านกราฟจาก craft-docx (เรดาร์ ฟอง สัญลักษณ์จุด ชื่อแกน ป้ายข้อมูล) โดยคงการจัดรูปแบบกราฟของ Doc4Me, ลายพื้นของธีม, สีพื้นของกลุ่ม, ผ้าใบที่ล็อก, การคำนวณสี DrawingML ครบทุกแบบ และการติดตามการแทรกหรือลบแถวและเซลล์ทั้งการอ่าน บันทึก ยอมรับ และปฏิเสธ

**การจัดหน้าและเอฟเฟ็กต์ตัวอักษร รอบสอง 2026-12-26:** เทสต์ layout ของ WordCraft ผ่าน 609 จาก 744 กรณีด้วยฟอนต์เริ่มต้น Sarabun (รอบก่อน 582) และ 631 กรณีเมื่อวัดด้วยฟอนต์เริ่มต้นของ WordCraft ซึ่งตัดผลของฟอนต์ออก พอร์ตรูปลอยเหนือย่อหน้าที่ยึด แท็บข้างรูปลอย เครื่องหมายเซลล์ที่ซ่อน คอลัมน์ที่เว้น เอฟเฟ็กต์ Outline, Shadow, Emboss, Engrave และการติดตามคอลัมน์กับเซลล์ ส่วนที่เหลือระบุไว้ในข้อจำกัดของ `CHANGELOG.md`

**การจัดหน้า รอบสาม 2026-12-26:** เทสต์ layout ของ WordCraft ผ่าน 639 จาก 744 กรณีด้วยฟอนต์เริ่มต้น Sarabun (รอบก่อน 609) และ 664 กรณีด้วยฟอนต์เริ่มต้นของ WordCraft (รอบก่อน 631) พอร์ตเครื่องหมายจบส่วน การอยู่กับย่อหน้าถัดไป เชิงอรรถที่ต่อหน้า ระยะบรรทัดหลายเท่า การบีบช่องว่างของข้อความเต็มแนว การชนขอบตารางลอย และข้อความแนวตั้งในเซลล์ ที่ยังไม่ตรงและไม่ได้ตั้งใจ ได้แก่ คำบรรยายที่อยู่กับแถวแรกซึ่งขอบล่างหนา ท้ายย่อหน้าในคอลัมน์ที่จัดสมดุลซึ่งต้องอยู่กับย่อหน้าถัดไป ย่อหน้าว่างที่ยึดวัตถุสูงเต็มหน้า และการจัดแนวเซลล์ในแถวที่ถูกตัดข้ามหน้า

**การจัดหน้า รอบสี่ 2026-12-27:** เทสต์ layout ของ WordCraft ผ่าน 648 จาก 744 กรณีด้วยฟอนต์เริ่มต้น Sarabun (รอบก่อน 639) และ 677 กรณีด้วยฟอนต์เริ่มต้นของ WordCraft (รอบก่อน 664) เรื่องที่รอบสามระบุว่ายังไม่ตรงทั้งสี่เรื่องพอร์ตแล้ว ได้แก่ คำบรรยายกับแถวแรกที่ขอบล่างหนา ท้ายย่อหน้าในคอลัมน์ที่จัดสมดุล ย่อหน้าว่างที่ยึดวัตถุสูงเต็มหน้า และการจัดแนวเซลล์ในแถวที่ถูกตัดข้ามหน้า กรณีที่เหลือส่วนใหญ่เป็นความต่างที่ตั้งใจหรือขึ้นกับฟอนต์

**พอร์ตส่วนที่เหลือ 2026-12-27:** นำเทสต์ของ WordCraft มารันใหม่ทั้งชุดหลังเพิ่มเทสต์ที่เดิมคอมไพล์ไม่ได้ จึงมีจำนวนรวมต่างจากรอบก่อน

| ส่วน | สถานะ |
|---|---|
| ดัชนีและสารบัญรูปที่ฟิลด์ครอบรายการ | พอร์ตแล้ว อัปเดตในที่เดิม |
| ตัวหนาที่ค้างในสมการ, ประวัติการแก้ไขหลังรับทั้งหมด, ลากวัตถุกลับหน้าก่อน, ข้อความของกล่องที่คัดลอก | พอร์ตแล้ว รวมการบีบอัดบันทึก revision ที่รายงานเดิมบอกว่าไม่มี |
| ตัวตรวจการเข้าถึง, วัตถุที่ซ่อน, เส้นเชื่อมในกลุ่ม, ผลค้นหาที่ตามการแก้ไข | พอร์ตแล้ว |
| ค่าปรับสีของรูปที่คิดจากรูปเดิม, การลบที่ติดตามในผลฟิลด์, เปรียบเทียบกับสำเนาที่บันทึก, การอ้างอิงจำนวนมาก | พอร์ตแล้ว |
| เส้นขอบของเซลล์ที่เลือก, การใส่รูปหลายรูป, ขนาดรูปตามเซลล์หรือคอลัมน์ | พอร์ตแล้ว |
| PAGE, PAGEREF และ SECTIONPAGES ตามหน้าจริง | พอร์ตแล้ว PAGEREF ในเนื้อหาอัปเดตเมื่อสั่ง Update Field |
| แถวที่เริ่มต้นหน้าและยาวเกินหน้า | พอร์ตแล้ว ไม่มีข้อความล้นหน้า |
| ตารางในเนื้อหาข้างรูป | พอร์ตแล้ว รวมการแบ่งแถวรอบรูปและการต่อในหน้าหรือคอลัมน์ถัดไป |
| วางตารางที่คัดลอกลงในเซลล์ (แทรกแถวหรือวางทับเซลล์) | พอร์ตแล้ว รายงานเดิมไม่ได้ระบุว่าขาด เพราะเทสต์ส่วนนี้คอมไพล์กับ Doc4Me ไม่ได้ |
| แถบเลือกข้อความที่ขอบหน้า | พอร์ตแล้ว |
| Read Aloud ตามภาษาของประโยค และ Speech Dispatcher บน Linux | พอร์ตแล้ว ยังไม่ได้ลองบน Windows และ macOS เครื่องจริง |
| เมนูและหน้าต่าง Drop Cap, เงื่อนไขปิดใช้งาน, Enter หลังตัวใหญ่ | พอร์ตแล้ว ฟอนต์เก็บที่ตัวอักษรตัวแรกแทนที่จะเก็บที่ย่อหน้า ตัวอักษรไทยขยายพร้อมสระและวรรณยุกต์ |
| `layoutInCell="0"` และลายน้ำรูปในหัวกระดาษที่เป็นตาราง | พอร์ตแล้ว |
| สีข้อความอัตโนมัติจากสไตล์รูปร่าง (`a:fontRef`) | พอร์ตแล้ว และเขียนกลับตอนบันทึก ซึ่ง WordCraft ไม่ได้เขียน |
| ระยะห่างหัวและท้ายกระดาษ และการเกลี่ยคอลัมน์ของ ODF | พอร์ตแล้ว |
| ชื่อเอกสารบนแถบชื่อของโปรแกรมอ่าน PDF (`DisplayDocTitle`) | มีอยู่แล้วใน krilla ฉบับ Doc4Me เพิ่มเทสต์จาก WordCraft |

ที่ยังไม่ผ่าน: เครื่องยนต์ 71, layout 98, docx 21, formats 4 และ doc 6 กรณี กลุ่มหลักคือขอบเขตเริ่มต้นของ Set As Default, ฟอนต์เริ่มต้น Sarabun, ชื่อโปรแกรมและข้อความแจ้ง, ปุ่มลัด, การกู้คืนที่เปิดเป็นเอกสารที่สอง, ขอบเขตของ `updateFields`

**เทสต์ที่ยังไม่ได้วัด:** มีราว 500 กรณีที่คอมไพล์กับ Doc4Me ไม่ได้ (เครื่องยนต์ราว 200, layout 116, docx 53, doc 38, render 33, formats 32, pdf 15) ยอดผ่านและไม่ผ่านไม่รวมกรณีเหล่านี้ รอบ 2026-12-27 ไล่ดูสาเหตุที่คอมไพล์ไม่ได้และเทียบฟิลด์ของโมเดลทั้งสองฝั่ง ส่วนใหญ่เรียกฟังก์ชันภายใน ชื่อที่ต่างกัน หรือส่วนช่วยเทสต์ที่ Doc4Me ไม่มี ฟีเจอร์ที่ขาดจริงและพอร์ตแล้วอยู่ในตารางข้างบน เทสต์กลุ่มนี้ยังไม่ได้รันทีละกรณี จึงยืนยันไม่ได้ว่าไม่มีความต่างเหลือ

**รอบไล่เทสต์ที่ยังไม่ผ่านทีละกรณี 2026-12-27:** อ่านเทสต์ WordCraft ที่ไม่ผ่าน แล้วแยกเป็นช่องว่างจริงกับความต่างที่ตั้งใจ

| จุดที่พบ | สถานะ |
|---|---|
| คำสั่งขั้นสูงของพจนานุกรม Hunspell | พอร์ตแล้ว ทำขึ้นใหม่ตามรูปแบบไฟล์ เพราะ crate `proof` ของ WordCraft ไม่มีซอร์สใน snapshot |
| กราฟและ SmartArt ใน HTML, RTF, ODT | พอร์ตแล้วเป็นรูป |
| สีของสมการใน .docx | พอร์ตแล้ว |
| คัดลอกและตัดข้อความที่ครอบทั้งตาราง | พอร์ตแล้ว ยกเว้นตอนเปิด Track Changes |
| ป้ายคำบรรยายภาพสองคำ แถบสีของสไตล์ตารางใหม่ รายชื่อฟอนต์สำรอง | พอร์ตแล้ว |
| ตารางเปอร์เซ็นต์ในหัวท้ายกระดาษที่รับมา | พอร์ตแล้ว |
| ขนาดรูปยาวบาง รูปในหัวกระดาษ รูปใน ODT และ TIFF แบบ JPEG | พอร์ตแล้ว |
| พื้นหลังของปลายทางตอนวาง และไฟล์พจนานุกรมที่เป็นลิงก์หรืออ่านอย่างเดียว | พอร์ตแล้ว |
| คอลัมน์ที่เริ่มใต้ตารางลอย และย่อหน้าที่มีแต่ตัวแบ่งหน้า | ต่างโดยตั้งใจ ปรับเทียบกับ PDF จาก Word จริงไว้แล้ว |
| หัวท้ายกระดาษบนหน้าแนวนอน | ต่างโดยตั้งใจ Doc4Me หมุนตามแผ่นแนวตั้ง ปิดได้ด้วยตัวเลือกของเอกสาร |
| ระยะเผื่อของวัตถุหมุน (`effectExtent`) | ต่างโดยตั้งใจ โมเดลเก็บคนละแบบ ผลที่บันทึกเท่ากัน |
| แถวที่แบ่งข้ามหน้า ตัวแบ่งหน้าในเซลล์ เชิงอรรถที่ต่อหน้า และเลขหน้าที่รูปใน ODT ยึดอยู่ | ยังต่าง ยังไม่ได้พอร์ต |
| กลุ่มปุ่มตัวเลือกจาก ODT เมื่อบันทึกเป็น .docx คำอธิบายการแก้สไตล์ที่ติดตาม และการเทียบเลขลำดับที่ต่างกัน | ยังต่าง ยังไม่ได้พอร์ต |

**จุดที่พบแล้วและพอร์ตเพิ่ม 2026-12-27:**

| จุดที่รอบก่อนระบุว่าเหลือ | สถานะ |
|---|---|
| ข้อความผิดพลาดของ PAGEREF ที่บุ๊กมาร์กหายไป | พอร์ตแล้ว รวมเชิงอรรถ กล่องข้อความ และหัวท้ายกระดาษ คำแปลครบ 90 ภาษา |
| กฎเยื้องของ Word 2003 (`doNotSuppressIndentation`) | พอร์ตแล้วสำหรับ .docx ตัวอ่าน .doc ยังไม่อ่านค่านี้ |
| ฟอนต์สำรองตาม `modern_fonts` | พอร์ตแล้ว ฟอนต์ที่ไฟล์ไม่ระบุกลุ่มยังใช้วิธีเดิมของ Doc4Me |
| เส้นฐานตามพิกเซลและ hinting บนจอ | พอร์ตแล้ว เลื่อนทั้งช่วงข้อความด้วยระยะเดียวเพื่อคงตำแหน่งสระและวรรณยุกต์ไทย |
| ขนาดช่องทำเครื่องหมายของฟอร์มรุ่นเก่า | มีอยู่ก่อนแล้ว รายงานรอบก่อนระบุผิด |

**Building Blocks:** รายงานเดิมระบุว่ายังไม่เต็ม เทียบซอร์สซ้ำแล้ว `insert.quickParts` และ `insert.autoText` ของ WordCraft บันทึก แทรก ลบ และแสดงรายการในเซสชันหรือในเอกสาร ซึ่ง Doc4Me ทำได้ครบ ทั้งสองโปรแกรมไม่มี Building Blocks Organizer

## วิธีตรวจและความหมายของผล

- สแกน `CommandSpec::new` ที่ประกาศ ID เป็นข้อความใน Rust ฝั่ง engine รวมประกาศหลายบรรทัด โดยตัดคำสั่งเทสต์ออก ได้ Doc4Me 836 ID, WordCraft 684 ID และตรงกัน 683 ID ข้อความ `.params(...)` ที่ดึงได้ต่างกัน 149 รายการ การสแกนนี้ไม่ขยาย macro ไม่ติดตามสัญญาที่เก็บในค่าคงที่ และไม่รวมคำสั่ง UI ที่ลงทะเบียนแยก
- ID ที่พบเฉพาะทะเบียน engine ของ WordCraft คือ `view.interfaceTheme` แต่ Doc4Me รับ ID นี้ใน UI อยู่แล้ว งานที่เหลือคือเทียบแพลตฟอร์มและความสามารถในการค้นพบคำสั่ง
- ตรวจ handler และเทสต์ของฟีเจอร์สำคัญ รัน CLI ของ Doc4Me กับข้อมูลตัวอย่างสำหรับ HTML `<mark>`, การแปลงข้อความเป็นตาราง และแค็ตตาล็อกชุดภาษา รายงานนี้ยังไม่ได้รันเทสต์เปรียบเทียบแบบสองฝั่งทุกคำสั่ง ข้อความพารามิเตอร์ต่างกันอาจเป็นแค่คำอธิบาย และพฤติกรรมอาจต่างกันได้แม้ข้อความตรงกัน
- ผล CI เดิมของ Doc4Me ผ่าน 2,906 กรณี ล้มเหลว 0 ข้าม 1 และ `cargo xtask ci` ผ่านทั้ง 6 ขั้น ใช้เป็นฐานสำหรับตรวจ regression ในรอบพอร์ตถัดไป [บันทึก CI](./scratch/doc4me-all-gates.log)

## งานที่ยืนยันว่าต้องทำ

| ลำดับ | ฟีเจอร์หรือคำสั่ง | ช่องว่าง | สิ่งที่ต้องทำใน Doc4Me | เกณฑ์ตรวจรับ |
|---|---|---|---|---|
| 1 | ปากกาไฮไลต์ข้อความ / `ui.highlighter` | WordCraft ลงสีให้ข้อความที่ลากเลือกได้ต่อเนื่องจนปิดโหมด Doc4Me มีการลงสีครั้งเดียวและมีปากกา Drawing Ink แยกต่างหาก | เพิ่มสถานะปากกาต่อหน้าต่างใน canvas เดิม เชื่อมปุ่ม Home, KeyTip และ Escape แล้วเรียก `format.highlight` เมื่อจบการลากเลือกที่ผู้ใช้เป็นผู้เริ่ม | ลากเลือกสองช่วงต่อกันได้ ยกเลิกด้วย Escape การคลิกหรือเลื่อน caret ไม่ลงสี เอกสารที่ห้ามแก้ไขไม่ถูกเปลี่ยน และ Undo ได้ทีละช่วง [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/ui-egui/src/app/commands.rs#L790) · [Doc4Me](./doc4me-latest/crates/ui-egui/src/ribbon.rs#L795) |
| 2 | `format.highlight` | เมื่อไม่ส่งสี WordCraft สลับสีล่าสุดที่เลือก แต่ handler ของ Doc4Me ใช้สีเหลือง | เพิ่มการจำสีล่าสุดและ toggle เมื่อไม่ส่งสี ให้การส่งสีโดยตรงจากสคริปต์ยังลงสีเดิม รองรับ `none` และ validation เดิม | เลือกสีเขียวแล้วใช้คำสั่งไม่ระบุสีกับช่วงใหม่ได้สีเขียว ใช้ซ้ำตาม semantics ของ WordCraft และคำสั่งที่ระบุสียังได้สีที่ระบุ [Doc4Me](./doc4me-latest/crates/engine/src/cmd/format.rs#L396) |
| 3 | HTML `<mark>` | CLI ของ Doc4Me เก็บเป็น `CharProps.shading` สีเหลือง ส่วน WordCraft เก็บเป็น `CharProps.highlight` | แก้ตัวนำเข้าและตัวส่งออก HTML ให้แยก semantic highlight, สีพื้นหลังของ span และสีพื้นหลังย่อหน้า จัดลำดับเมื่อลักษณะซ้อนกัน | นำเข้าและวาง HTML แล้วบันทึก DOCX เปิดกลับได้ highlight เดิม HTML round-trip ใช้ `<mark>` และ CSS background ของ span ยังเป็น shading [ไฟล์ที่รันจริง](./scratch/doc4me-parity-mark.json) · [WordCraft #11135](https://github.com/storytold/wordcraft/commit/a82db0979) |
| 4 | `layout.fitOnePage` | Doc4Me เก็บขีดจำกัดข้ามการเปิด DOCX แล้ว แต่ยังไม่คืนโควตาฟอนต์และระยะห่างแยกกันเมื่อนำค่าการจัดรูปแบบเดิมกลับ และช่วงพารามิเตอร์/ลำดับลองปรับต่างกัน | ขยาย metadata แบบอ่านค่าเดิมได้ เพื่อเก็บการจัดรูปแบบก่อนและหลังในตำแหน่งที่เกี่ยวข้อง คืนโควตาเฉพาะองค์ประกอบที่คืนค่าจริง เทียบตาราง candidate, ค่าเริ่มต้นและขอบเขตงานจัดหน้า | ครอบคลุมคืนเฉพาะฟอนต์หรือระยะห่าง สลับย่อหน้า ไม่ย่อข้อความที่ไม่เกี่ยวข้อง เปิด DOCX เก่า/ใหม่ Undo/Redo และย่อลงหนึ่งหน้าเท่านั้น [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page/fit_page.rs#L800) · [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L608) |
| 5 | `file.strictReport` / Strict PDF | Doc4Me แจ้งภาพที่หายตอนนำเข้า DOCX ได้แล้ว แต่ยอดรวมไม่รวมภาพที่เกินเพดาน 256 และมีเพียง `truncated` รวม WordCraft มีธงภาพ/อักขระแยกและสาเหตุ `unsupported_format` | เพิ่มตัวนับรายการเฉพาะที่มีเพดานหน่วยความจำและคงขนาดรายการตอบกลับเดิม แยกธงและสาเหตุพร้อมคงฟิลด์เดิม ตรวจต้นทางจากเรื่องและตัวถอดรหัส PDF ที่ใช้งานจริง | ภาพหายต่างกัน 300 ภาพรายงานยอด 300 แสดง 256 และติดธงถูกประเภท ภาพซ้ำไม่ถูกนับเพิ่ม พร้อมทดสอบภาพเสีย รูปแบบที่ไม่รองรับ และไม่มีไฟล์ออกเมื่อ strict ล้ม [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/strict.rs) · [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L870) |
| 6 | `proof.packs`, `proof.installPack`, `proof.removePack` | ตัวแพ็กครบ 75 และมีกฎแบ่งคำ 68 ตามรายการอ้างอิง แต่สัญญาต่างกัน Doc4Me ใช้แค็ตตาล็อกคงที่และ engine ติดตั้งจากโฟลเดอร์ ส่วนเดสก์ท็อปมีเส้นทางดาวน์โหลด WordCraft เปิดเผยการ refresh, progress เป็นไบต์ และข้อผิดพลาดเป็นรายภาษา | คงเส้นทางติดตั้งจากโฟลเดอร์ เพิ่มหรือประกาศสัญญาที่อ่านได้สำหรับสถานะการดาวน์โหลดและ provenance ถ้าพอร์ต refresh ให้ตรวจ index ที่ตรึงไว้และรักษาการให้ผู้ใช้เปิดบริการออนไลน์เอง ตรวจผลการถอนทะเบียนและนโยบายลบโฟลเดอร์ที่แอปสร้างเอง | ทดสอบ 75 แพ็กเดิม การเปลี่ยนภาษาเฉพาะภูมิภาค สถานะระหว่างดาวน์โหลด ข้อผิดพลาด ดาวน์โหลดซ้ำ และถอนแพ็กโดยไม่ลบโฟลเดอร์ผู้ใช้ [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/packs/store.rs) · [Doc4Me](./doc4me-latest/crates/engine/src/cmd/packs.rs#L9) |
| 7 | `table.split`, `table.fromText`, `table.toText` | Doc4Me แยกเซลล์ตามจำนวนคอลัมน์และปฏิเสธหลายเซลล์ WordCraft มี `rows` และ `mergeFirst` และรองรับตัวคั่นกำหนดเอง ขณะทดสอบ Doc4Me ปฏิเสธ `separator: other` | เพิ่มตัวเลือกใน table model และ handler เดิม ให้ครอบคลุมแถว คอลัมน์ การ merge ก่อน split, ตัวคั่น Unicode และการแปลงเฉพาะแถวที่เลือก | ทดสอบตารางรวมเซลล์ เนื้อหาหลายย่อหน้า ตัวคั่นหลายภาษา แถวที่ไม่ถูกเลือก การบันทึก DOCX เปิดกลับ และ Undo ที่คืน grid ตรงเดิม [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L885) |
| 8 | `layout.columns` | WordCraft มี `apply: selection` และเลือก scope นี้โดยปริยายเมื่อเลือกข้อความใน body Doc4Me รองรับ section, document และ forward | เพิ่ม scope สำหรับ selection ด้วย section breaks ของ Doc4Me ตรวจรูปแบบที่หน้าแคบและคงพารามิเตอร์ apply ที่สคริปต์เดิมระบุไว้ | เลือกข้อความกลางย่อหน้าแล้วข้อความรอบข้างยังใช้คอลัมน์เดิม ต้องคืนค่าด้วย Undo ครั้งเดียว และพิมพ์เอกสารหลังเปิดกลับได้ [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L469) · [WordCraft #11768](https://github.com/storytold/wordcraft/commit/14bf3f191) |
| 9 | `edit.goto` | WordCraft รับ `pageBy` เพื่อไปหน้าสัมพัทธ์จาก caret; Doc4Me มีรูปแบบ jump ของตัวเอง แต่ handler ไม่มี `pageBy` และ CLI คืนตำแหน่งเดิมเมื่อส่งเพียงค่านี้ในเอกสารตัวอย่าง | เพิ่ม alias/พารามิเตอร์ `pageBy` ให้ใช้ print-layout และเส้นทางไปหน้าที่มีอยู่ กำหนด precedence เมื่อส่งทั้ง absolute และ relative | ทดสอบเดินหน้าและถอยหลังในเอกสารหลายหน้า เอกสารถูกจัดหน้าใหม่ และค่าที่เกินหน้าสุดท้าย พร้อมรักษารูปแบบ `to` เดิม [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L1075) |
| 10 | `insert.quickParts`, `insert.autoText` | WordCraft มีที่เก็บ building blocks ในเอกสารและชุดผลลัพธ์แยกตามขอบเขต Doc4Me ใช้ handler เดียวกันสำหรับชื่อบล็อกและยังต้องเพิ่มขอบเขตเอกสารตามสัญญา upstream | ใช้ representation สำหรับ building blocks ที่ Doc4Me รองรับแล้ว เชื่อม `in: document` กับการบันทึก/เปิดไฟล์ รักษาชื่อซ้ำและลำดับค้นหาแบบกำหนดได้ | ทดสอบบล็อกมีตาราง/ข้อความจัดรูปแบบ ชื่อซ้ำสอง scope, DOCX save/reopen และไม่ปะปนระหว่างสองเอกสาร [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L463) |
| 11 | ประกาศ `view.interfaceTheme` | มี alias ใน UI ของ Doc4Me แล้ว จุดที่ต่างจาก WordCraft คือชั้นที่ประกาศและการค้นพบจาก engine/CLI | ระบุให้ชัดว่าคำสั่งเป็นของ UI ให้คำสั่งปรากฏใน help/MCP แบบเชื่อมหน้าต่างตามขอบเขตจริงโดยไม่ทำซ้ำ implementation | ทดสอบค่าที่รับ ผลลัพธ์ ระบบเปลี่ยนธีมและการบันทึก preference และให้ CLI headless รายงานความสามารถตามจริง [Doc4Me](./doc4me-latest/crates/ui-egui/src/lib.rs#L1580) |
| 12 | `ui.recoveryReclaim` / `file.recover` | WordCraft มีขั้นยืนยัน reclaim backups และผลลัพธ์ของคำสั่ง Doc4Me มีรายการกู้คืนและคำสั่ง restore/discard แต่ยังไม่มี handler `ui.recoveryReclaim` | ใส่ทางเข้าจากหน้า Recovery และหน้าต่างยืนยันบนกลไกจัดการสำเนากู้คืนเดิม ระบุไฟล์ที่แอปเป็นเจ้าของและไฟล์ที่กำลังใช้ แยกยกเลิกกับลบจริง | ทดสอบยกเลิก สำเนาที่เปิดอยู่ ไฟล์ที่ไม่ใช่ของแอป ข้อผิดพลาดระหว่างลบ และไม่แตะเอกสารฉบับจริง [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/ui-egui/src/app/commands.rs#L822) · [Doc4Me](./doc4me-latest/crates/engine/src/recovery.rs#L120) |

## งานเทียบเพิ่มเติมจากการเปลี่ยนแปลงของ WordCraft

รายการนี้เป็นงานตรวจรับก่อนตัดสินใจพอร์ต ให้รันตัวอย่างเดียวกันทั้งสอง snapshot แล้วบันทึกสถานะว่าเท่ากัน ต่างกัน หรือ Doc4Me ตั้งใจใช้พฤติกรรมของตนเอง

| กลุ่ม | หลักฐาน upstream | สิ่งที่ต้องทำและกรณีตรวจรับ |
|---|---|---|
| เปรียบเทียบเอกสาร | [ฟิลด์ที่ผลเปลี่ยน #6268](https://github.com/storytold/wordcraft/commit/98c631823), [ฟิลด์ที่โค้ดเปลี่ยน #11715](https://github.com/storytold/wordcraft/commit/2c3b31eea) | เทียบ Compare บน MERGEFIELD/PAGEREF, ฟิลด์ที่ผลเดิมแต่โค้ดต่าง และ control field ที่ถูก toggle หากต่าง ให้เก็บฟิลด์เป็นฟิลด์ที่ยังอัปเดตได้และไม่สร้าง revision ปลอม |
| Header/Footer และการเชื่อม section | [เข้า header/footer โดยไม่แก้เอกสาร](https://github.com/storytold/wordcraft/commit/ba1fb5921), [Link to Previous](https://github.com/storytold/wordcraft/commit/27086b667), [legacy footer](https://github.com/storytold/wordcraft/commit/9e3f66653) | วัด dirty/undo เมื่อเข้า story ที่มีอยู่ ทดสอบแยก first/even/default และทรงของ footer ที่มีวัตถุลอย ตรวจให้ DOCX เปิดกลับแล้วยังเชื่อมเฉพาะ section ที่ขอ |
| Comments, Ribbon, Styles และ zoom | [#7907](https://github.com/storytold/wordcraft/commit/89b49389f), [Ribbon focus](https://github.com/storytold/wordcraft/commit/b8b51bcaf), [zoom](https://github.com/storytold/wordcraft/commit/b7a8f1694), [#8138](https://github.com/storytold/wordcraft/commit/df7af8535) | เทสต์ Enter เป็นบรรทัดใหม่และ Ctrl+Enter ส่งครั้งเดียวในการตอบ การคลิกแท็บแล้วพิมพ์ในหลายหน้าต่าง การคลิกกลางที่ Styles pane และความสอดคล้องของค่า zoom ที่ status bar |
| รายการล่าสุดและ preference ข้าม process | [merge รายการ](https://github.com/storytold/wordcraft/commit/0db5b8872), [Clear Recent](https://github.com/storytold/wordcraft/commit/70fd925d5) | เปิดสอง process ที่โปรไฟล์ทดสอบเดียวกัน บันทึกรายการล่าสุด/รายการที่ปักหมุดตามลำดับสลับ แล้วตรวจว่าการล้างไม่ดึงรายการที่เคยล้างกลับมา หากต่าง ใช้กลไกบันทึกแบบ atomic ของ Doc4Me และคงลำดับ/จำนวนรายการ |
| Layout และการวัด | [Keep with next #6593](https://github.com/storytold/wordcraft/commit/acbbb34f6), [การวัด canvas](https://github.com/storytold/wordcraft/commit/e18fa4bcd), [Helvetica macOS](https://github.com/storytold/wordcraft/commit/913a34f01) | ทำ fixture สำหรับ keep-chain, hidden page break, page-positioned frames และฟอนต์ที่เกี่ยวข้อง เทียบหน้า/ตำแหน่ง ไม่ปรับลดเกณฑ์ทดสอบ corpus เดิม |
| Windows, การเข้าถึง และแพลตฟอร์ม | [I-beam Windows](https://github.com/storytold/wordcraft/commit/a14258acd), [KeyTips/F6, maximized, RTL tables, ODF](https://github.com/storytold/wordcraft/commit/a82db0979), [หน่วยความจำ GPU](https://github.com/storytold/wordcraft/commit/78e06e53f) | รัน Windows จริงสำหรับ cursor, F6, KeyTips และสถานะหน้าต่าง ตรวจ round-trip ODT text box และ RTL tables ฝั่ง Doc4Me วัดหน่วยความจำ GPU แยกจากความถูกต้องของเอกสาร |
| Repeat และการเลือก | [Repeat](https://github.com/storytold/wordcraft/commit/e9dff2d14), [การปฏิเสธคำสั่งแก้ไข](https://github.com/storytold/wordcraft/commit/7377597fd) | หลังคำสั่งสำเร็จ ใช้ Repeat แล้วเทียบ selection/undo; หลังคำสั่งที่ถูกปฏิเสธ ให้ Repeat ยังชี้คำสั่งก่อนหน้า ตรวจจาก UI และ channel ที่เรียก engine |

## คำสั่ง UI ที่ต้องจับคู่กับ Doc4Me

สแกนชื่อ UI ที่ขึ้นต้น match arm ในตัว dispatch ของ WordCraft ได้ 47 ชื่อ พบ 20 ชื่อที่ตัวสแกนไม่พบข้อความตรงกันในซอร์ส UI ของ Doc4Me ให้ตรวจทางเข้าที่เทียบเท่ากันก่อนเพิ่ม alias หรือพอร์ตฟีเจอร์ [ตัว dispatch WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/ui-egui/src/app/commands.rs)

| ID | งานตรวจและเกณฑ์รับ |
|---|---|
| ui.citations.provider | จับคู่การเลือก provider กับงานอ้างอิงของ Doc4Me แล้วเทสต์เปลี่ยน provider โดยคง citations เดิม |
| ui.contextMenu | จับคู่เมนูบริบทและเทสต์เปิดจากเมาส์/คีย์บอร์ดบนข้อความ ตาราง และวัตถุ |
| ui.discord | บันทึกการตัดสินใจว่ามีช่องทางชุมชนของ Doc4Me หรือไม่ และเลือกปลายทางของผลิตภัณฑ์ให้ถูกต้อง |
| ui.displayServer | เทียบการเลือกและรายงาน display server บน Linux ทดสอบ Wayland และ X11 |
| ui.embeddedFile | จับคู่เมนูไฟล์ฝังกับ object.saveEmbedded เทสต์การเลือกและการบันทึกสำเนา |
| ui.focusRibbon | ทดสอบคีย์บอร์ดเข้า Ribbon และคืนโฟกัสให้เอกสาร |
| ui.highlighter | ทำตามงานลำดับ 1 ทดสอบ Ribbon, KeyTip และ gesture |
| ui.openEmbeddedWith | เทียบตัวเลือกแอปเปิดไฟล์ฝัง การยกเลิก และกรณีไม่มีแอปที่เลือก |
| ui.paneDock | เทียบ pane ที่ย้ายตำแหน่งได้กับ Styles Pane ตรวจตำแหน่งและ preference หลังเปิดใหม่ |
| ui.printCancel | เทสต์ยกเลิกก่อนส่งงานพิมพ์และกลับเอกสารโดยคงการแก้ไข |
| ui.printPage | เทียบการนำทางใน Print Preview ทดสอบหน้าแรก หน้าสุดท้าย และเลขหน้าที่ไม่มี |
| ui.quickAccessToolbar | เทียบการเพิ่ม ลบ และจัดลำดับปุ่มแล้วเปิดแอปใหม่ |
| ui.quit | พอร์ตแล้ว ถามทีละเอกสารที่ยังไม่บันทึกและยกเลิกได้ ตรวจด้วย `quitting_asks_about_every_unsaved_document` |
| ui.recoveryReclaim | ทำตามงานลำดับ 12 และตรวจว่า reclaim เฉพาะไฟล์กู้คืนที่เข้าเกณฑ์ |
| ui.resetInterfaceSize | เทียบการคืนค่า interface scale ที่ DPI ต่างกันและการจำค่าหลังเปิดใหม่ |
| ui.saveAsTemplate | เทียบ File › Save As และเทสต์ใช้เทมเพลตเปิดเอกสารใหม่โดยรักษาสถานะงานค้าง |
| ui.scrollSpeed | เทียบความเร็วล้อเมาส์หลายระดับบนหน้าเดียวกัน |
| ui.startScreen | เทียบการเปิดแอปปกติและการเปิดแอปพร้อมไฟล์ |
| ui.statusCount | เทียบตัวนับบนแถบสถานะระหว่างแก้ไขและระหว่างเลือกข้อความ |
| ui.touchpadScrollSpeed | เทียบการเลื่อน touchpad และการจำค่าข้าม session |

## เกณฑ์ปิดงานให้ครบ

1. ทำงานที่ยืนยันแล้วก่อน โดยเพิ่มเทสต์ที่เห็นความต่างก่อนแก้ ใช้ model, Session, Undo และ Save Changes ของ Doc4Me เดิม เพิ่มตัวเลือกหรือ alias แบบเข้ากันได้เมื่อมีสคริปต์เดิมพึ่งพาพฤติกรรม
2. ตรวจทุก ID ในภาคผนวกและทุกเส้นทาง UI ด้านบน ให้แต่ละรายการมีผลเทสต์หรือหลักฐานจาก handler คำอธิบายที่ต่างอย่างเดียวให้แก้เอกสารหรือ schema กรณีพฤติกรรมต่างให้เพิ่ม fixture พร้อมเกณฑ์ตรวจรับ
3. เทียบคำสั่ง ID ตรงกันที่สัญญาเหมือนกันหรือดึงไม่ได้ด้วยชุดทดสอบสองฝั่ง ตรวจผลตอบกลับ โครงสร้างเอกสาร selection, dirty, Undo/Redo และกรณีผิดพลาด งานนอกทะเบียนคำสั่งใช้ fixture ของ UI การจัดหน้า และไฟล์ round-trip
4. รัน cargo build --workspace --locked และ cargo xtask ci รวมทั้งเทสต์แพลตฟอร์มที่เกี่ยวข้อง บันทึก SHA และผลทดสอบก่อน commit และ push

## ภาคผนวก สัญญาคำสั่งชื่อเดียวกันที่ต่างกัน 149 รายการ

ด้านล่างคือข้อความประกาศพารามิเตอร์สองฝั่งและงานตรวจต่อทีละคำสั่ง เครื่องหมาย — หมายถึงตัวสแกนดึงข้อความประกาศไม่ได้ ให้ตรวจทะเบียนจริงจากลิงก์ รายการที่อ้างหมายเลขงานยืนยันพฤติกรรมแล้ว ส่วนที่เหลือต้องตรวจ handler หรือ UI เพิ่มก่อนสรุปว่าต้องแก้พฤติกรรม

### arrange (2 รายการ)

#### `arrange.bounds`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `to` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ inline กับวัตถุลอย ขอบเขต selection และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L445)

  ````{"width"?: pt, "height"?: pt, "x"?: pt, "y"?: pt, "page"?: n} (x/y: the top-left on page `page` (0-based, default its page); moving an inline object floats it)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L308)

  ````{"width"?: pt, "height"?: pt, "x"?: pt, "y"?: pt, "page"?: n, "to"?: Pos} (x/y: the top-left on page `page` (0-based, default its page); moving an inline object by x/y floats it. to: an In Line with Text object moves to that text position and stays inline, as a drag does)````


#### `arrange.copyTo`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `to` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ inline กับวัตถุลอย ขอบเขต selection และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L448)

  ````{"x": pt, "y": pt, "page"?: n} (Ctrl+drag: copy the selected object to this page point; the original and clipboard stay unchanged)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L311)

  ````{"x": pt, "y": pt, "page"?: n} | {"to": Pos} (Ctrl+drag: a copy of the selected object lands with its top-left there, or an In Line with Text one at the text position `to`, and is selected; the original and the clipboard stay as they were)````


### canvas (1 รายการ)

#### `canvas.member`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

**รอบพอร์ตล่าสุด** คำสั่งแบบไม่ระบุ index แสดงสมาชิกทั้งหมดแม้เลือกสมาชิกอยู่ และยังแก้สมาชิกที่เลือกได้โดยระบุค่าแก้ไข เพิ่มเทสต์ว่าการอ่านรายการไม่เพิ่ม Undo และปฏิเสธ index ติดลบ

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/canvas.rs#L77)

  ````{"index": n, "x"?: pt, "y"?: pt, "width"?: pt, "height"?: pt, "delete"?: bool} (moves, resizes or removes member `index` of the selected canvas; x/y from the canvas's top-left; with no change, returns the members)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/canvas.rs#L112)

  ````{"index"?: n, "x"?: pt, "y"?: pt, "width"?: pt, "height"?: pt, "delete"?: bool} (moves, resizes or removes member `index` of the selected canvas; x/y from the canvas's top-left; without index, returns the members)````


### defaults (1 รายการ)

#### `defaults.reset`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบเอกสารปัจจุบัน เอกสารใหม่ และค่าหลังเปิดแอปใหม่

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/defaults.rs#L26)

  ````{} — clears Doc4Me's saved font, paragraph, page and style defaults for new blank documents````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/defaults.rs#L32)

  ````{} — deletes the Normal template: new documents use WordCraft's built-in formatting again. Can't be undone. Open documents don't change.````


### design (3 รายการ)

#### `design.scaleFontSizes`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบเอกสารปัจจุบันและเอกสารใหม่ ตรวจ style, default และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/design.rs#L70)

  ````{"delta": pt (-1638..1638, not 0) | "percent": number (-99..1000, not 0)} (exactly one; scales explicit style sizes and the document default; direct run formatting stays as is)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/design.rs#L72)

  ````{"delta": pt (-1638..1638, not 0) | "percent": number (-99..1000, not 0; 10 = +10%)} (exactly one)````


#### `design.setDefault`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `scope` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบเอกสารปัจจุบันและเอกสารใหม่ ตรวจ style, default และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/design.rs#L82)

  ````{} — save this document's body font and size as the defaults for new documents````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/design.rs#L85)

  ````{"scope"?: "document" (changes nothing) | "new" (the default)} — the document's style set, document defaults, theme fonts and colours and paragraph spacing, saved in the Normal template for new documents````


#### `design.themeColors`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `name` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบเอกสารปัจจุบันและเอกสารใหม่ ตรวจ style, default และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/design.rs#L60)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/design.rs#L61)

  ````{"name": string (see design.themes)}````


### document (1 รายการ)

#### `document.paragraph`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L196)

  ````{"path": [n], "story"?: Story}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L188)

  ````{"path": [n], "story"?: Story} → {"paragraph": Paragraph, "resolved": ResolvedPara, "revisionSpans"?: [{"start": byte, "end": byte, "ins"?: revision ID, "del"?: revision ID}]} — offsets are zero-based, half-open UTF-8 byte ranges in stored paragraph.text, including three bytes per inline object placeholder````


### edit (9 รายการ)

#### `edit.find`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L169)

  ````{"text": string, "matchCase"?: bool, "wholeWord"?: bool, "matchPrefix"?: bool, "matchSuffix"?: bool, "ignorePunct"?: bool, "ignoreSpace"?: bool, "fuzzy"?: bool (Sounds like (Japanese)), "wildcards"?: bool, "special"?: bool (^p ^t ^# … codes, default true), "regex"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L127)

  ````{"text"?: string (omit to open Navigation), "matchCase"?: bool, "wholeWord"?: bool, "matchPrefix"?: bool, "matchSuffix"?: bool, "ignorePunct"?: bool, "ignoreSpace"?: bool, "wildcards"?: bool, "special"?: bool (^p ^t ^# … codes, default true), "regex"?: bool}````


#### `edit.goto`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 9 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L209)

  ````{"page"?: n, "bookmark"?: string, "paragraph"?: n, "to"?: "p3" | "s2" | "l10" | "s2p3" | "p3l4" | "+2" | "-1" | "%50" (Word's Go To destinations; a bare number is a page)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L168)

  ````{"page"?: n, "pageBy"?: int (pages forward, negative back, from the caret's page), "bookmark"?: string (selects its text), "paragraph"?: n}; none opens Find and Replace on its Go To tab````


#### `edit.paste`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `privateClipboard` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L136)

  ````{"text"?: string, "html"?: string, "rtf"?: string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L92)

  ````{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool}````


#### `edit.pasteMerge`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `html`, `privateClipboard`, `rtf` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L143)

  ````{"text"?: string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L100)

  ````{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool}````


#### `edit.pasteNestedTable`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `privateClipboard` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L137)

  ````{"text"?: string, "html"?: string, "rtf"?: string} (a copied table is inserted inside the destination cell)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L95)

  ````{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool} (a copied table with the caret in a table cell nests in that cell; Paste instead inserts its rows or overwrites the cells from the caret's)````


#### `edit.pasteSpecial`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `picture`, `privateClipboard` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/paste.rs#L29)

  ````{"as"?: "formatted"|"rtf"|"html"|"text", "text"?: string, "html"?: string, "rtf"?: string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/paste.rs#L43)

  ````{"as"?: "formatted"|"rtf"|"html"|"picture"|"text", "text"?: string, "html"?: string, "rtf"?: string, "picture"?: base64, "privateClipboard"?: bool}````


#### `edit.replace`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `remaining`, `replaced`, `selected` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L196)

  ````{"text": string, "with": string, …options of edit.replaceAll}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L149)

  ````{"text": string, "with": string, …options of edit.replaceAll} — Word's Replace button: replaces the match only when it is already selected, then selects the next one. The first call on a caret replaces nothing; call again to replace the selected match, or use edit.replaceAll for every match. Returns {"replaced": 0 | 1, "remaining": n, "selected": {start, end} | null}````


#### `edit.replaceAll`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L207)

  ````{"text": string, "with": string (^p ^t ^& ^c …; \\1 with wildcards), …options of edit.find}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L166)

  ````{"text": string, "with": string (^p ^t ^& ^c …; \\1 with wildcards; with regex also $1 ${n} ${name} $0 $$ \\1 \\n (paragraph mark) \\t), …options of edit.find} (with AutoFormat's smart quotes on, a " or ' typed in `with` goes in curly by the character before it, as typing does, except with regex or special: false (taken as written); ^034 and ^039 stay straight; a match that already reads so, curled the same kind, is left and not counted); replaces in the main text, headers, footers, footnotes, endnotes and text boxes, wherever the caret is. If any one story needs more than 100,000 replacements, nothing is changed.````


#### `edit.undoTo`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบข้อความ selection และ Undo/Redo เมื่อส่งและไม่ส่งตัวเลือก รวมค่าผิด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/edit.rs#L102)

  ````{"count": n (1 = newest step; n undoes the newest n steps, at most the undo depth)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/edit.rs#L61)

  ````{"count": n (1 = the newest step, like edit.undo; n undoes the newest n steps at once; at most the undo depth)}````


### equation (1 รายการ)

#### `equation.deleteSurrounding`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/equation.rs#L49)

  ````{"before": n, "after": n} (equation units removed on each side of the caret)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/equation.rs#L46)

  ````{"before": n, "after": n}````


### file (18 รายการ)

#### `file.close`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `force`, `save` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L165)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L144)

  ````{"save"?: bool (desktop app's control channel and MCP bridge only: save the shown document, then close it; it does not apply to a background `doc`, which needs force or its own save first), "force"?: bool (desktop app's control channel and MCP bridge only: without save or force a document with unsaved changes is an error and stays open; with force the changes are discarded. Headless sessions never ask; file.closeDocument closes a document there)}````


#### `file.closeDocument`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `force`, `id` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L171)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L151)

  ````{"id"?: n (an open document, see view.switchWindows; default the active one), "force"?: bool (discard unsaved changes; without it a document with unsaved changes is an error and stays open)} → {"closed": id, "active": id, "documents": [{"id", "title", "path", "dirty", "active"}]}; closing the last document leaves a new blank one````


#### `file.encrypt`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L54)

  ````{"password": string (Word documents are saved encrypted with it) | null or "" (saved unencrypted)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L103)

  ````{"password": string (Word packages and OpenDocument text files (.odt, .ott) are saved encrypted with it; a save in another format is refused, a `copy` is not) | null or "" (saved unencrypted)}````


#### `file.exportPdf`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L60)

  ````{"path": string, "strict"?: bool, "markup"?: bool (Print Markup: tracked changes marked up and each page scaled down beside the comments in balloons; default file.printMarkup)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L106)

  ````{"path": string, "markup"?: bool (Print Markup: tracked changes marked up and each page scaled down beside the comments in balloons; default file.printMarkup), "strict"?: bool (refuse, writing nothing, if a character can't be drawn or a picture is missing; see file.strictReport)}````


#### `file.exportPng`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L72)

  ````{"path": string, "page"?: n (1-based), "scale"?: px per pt, "strict"?: bool, "markup"?: bool (the page with its comments in balloons beside it; default file.printMarkup)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L120)

  ````{"path": string, "page"?: n (1-based), "scale"?: px per pt, "markup"?: bool (the page with its comments in balloons beside it; default file.printMarkup), "strict"?: bool (refuse, writing nothing, if a character on the page can't be drawn or a picture is missing; see file.strictReport)}````


#### `file.inspect`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L390)

  ````{"remove"?: ["comments", "revisions", "properties", "hidden", "headers"]}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L72)

  ````{"remove"?: ["comments", "revisions", "properties", "hidden", "headers"]} → {found: {comments, revisions, properties, hiddenText, hiddenCount, hidden: [{story: "body|header|footer|footnote|endnote|comment|textBox", part?, text}] (at most 1000), truncated, unsupported: [{story, object: "table|opaque", ..}] (hidden text not inspected: table styles, verbatim objects), headers}, removed, residual: [..] (hidden text a removal couldn't reach), removedNotes: [{kind, part, text}] (notes whose hidden reference was removed)}; whole hidden paragraphs go with their marks; the removals are refused while the document tracks changes````


#### `file.new`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L34)

  ````{"template"?: "blank|sample|letter|resume|report|memo"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L91)

  ````{"template"?: "blank|sample|letter|resume|report"}````


#### `file.newFromTemplate`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `data`, `password`, `replaceBlank` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L418)

  ````{"path": string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L129)

  ````{"path": string, "data"?: base64 (the template's bytes; `path` then only names it), "password"?: string (for a password-protected template), "replaceBlank"?: bool (an untouched blank document gives way to it, as to a file file.open opens)} → a new, untitled document from the template, attached to it````


#### `file.open`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L37)

  ````{"path": string, "data"?: base64 (the file's bytes; `path` then only names it), "password"?: string (for a password-protected Word document), "remote"?: bool (the source is a cloud download; Save asks where to keep a local copy)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L92)

  ````{"path": string, "data"?: base64 (the file's bytes; `path` then only names it), "password"?: string (for a password-protected Word or OpenDocument text file)}````


#### `file.options`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `customDictionary`, `defaultFileLocation`, `pasteAdjustsSpacing` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/options.rs#L22)

  ````{"pane"?: "general|display|proofing|save|typography|language|accessibility|advanced|trustCenter|agents", "author"?: string, "initials"?: string, "units"?: "inches|centimeters|millimeters|points|picas|auto" (auto: follows the region), "region"?: string (locale tag such as pl-PL; auto follows the system), "dictionariesFolder"?: string (folder of Hunspell .aff/.dic files searched first; auto searches the system locations), "userTemplatesFolder"?: folder | null (File › New's personal templates), "defaultFont"?: font name | "auto", "defaultFontSize"?: points 1–1638 | "auto" (new blank documents), "defaultLanguage"?: BCP 47 tag | "auto" (new blank documents), "typingReplacesSelection"?: bool, "insertKeyOvertype"?: bool, "overtype"?: bool, "marks"?: {"tabs"?: bool, "spaces"?: bool, "paragraphs"?: bool, "hidden"?: bool}, "checkSpelling"?: bool, "markGrammar"?: bool, "ignoreUppercase"?: bool, "ignoreNumbers"?: bool, "ignoreInternet"?: bool, "addWords"?: [string], "removeWords"?: [string], "pasteSame"|"pasteBetween"|"pasteOther"?: "keep|merge|text" (Paste within this document, between documents, from other programs), "logicalCursor"?: bool, "rtlDefault"?: bool (Bidirectional text), "grammarRules"?: {"capitalization"|"repeated"|"wordForms"|"punctuation"|"spacing"?: bool} (Writing Style › Settings)} — with any setting it changes them and opens nothing; without, it opens File › Options (at `pane`). Returns the settings.````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/options.rs#L24)

  ````{"pane"?: "general|display|proofing|save|language|accessibility|advanced|agents", "author"?: string, "initials"?: string, "units"?: "inches|centimeters|millimeters|points|picas|auto" (auto: the region's), "region"?: string (a locale tag like pl-PL, saved: the paper File › New starts on, the default units and the decimal separator; auto: the system's), "typingReplacesSelection"?: bool, "pasteAdjustsSpacing"?: bool (paste adds the missing space after . ! ? before pasted words; default on), "insertKeyOvertype"?: bool, "overtype"?: bool, "marks"?: {"tabs"?: bool, "spaces"?: bool, "paragraphs"?: bool, "hidden"?: bool}, "checkSpelling"?: bool, "markGrammar"?: bool, "ignoreUppercase"?: bool, "ignoreNumbers"?: bool, "ignoreInternet"?: bool, "dictionariesFolder"?: string (a folder of Hunspell .aff/.dic files searched first, saved; auto: clear the configured folder), "customDictionary"?: string (a custom-word dictionary file like custom.dic, saved; auto: the default custom-dictionary.txt in the settings folder), "userTemplatesFolder"?: string (the folder File › New lists personal templates from, saved; auto: the app's own Templates folder; not a network folder), "defaultFileLocation"?: string (fallback folder for Open and Save As, saved; a remembered folder takes priority; auto: clear the fallback; local folder only), "addWords"?: [string], "removeWords"?: [string]} — with any setting it changes them and opens nothing; without, it opens File › Options (at `pane`). Returns the settings.````


#### `file.printPdf`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `compress`, `pagesPerSheet`, `paper` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L87)

  ````{"path": string, "range"?: "all" | "current" | "selection" (the pages the selection touches) | "custom", "pages"?: "1-3,5" (implies custom), "parity"?: "all" | "odd" | "even", "copies"?: 1-999, "collate"?: bool (default true)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L133)

  ````{"path": string, "pagesPerSheet"?: 1 | 2 | 4 | 6 | 9 | 16 | "booklet" | "bookletReverse", "range"?: "all" | "current" | "selection" (the pages the selection touches) | "custom", "pages"?: "1-3,5" (implies custom), "parity"?: "all" | "odd" | "even", "copies"?: 1-999, "collate"?: bool (default true), "paper"?: "none" | Layout › Size name | [width,height] in points (scale every page to this paper, centred; the document keeps its size), "compress"?: bool (default true: compress the PDF's content streams; false writes the same pages uncompressed, which is larger)````


#### `file.properties`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `linkTarget`, `value` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L184)

  ````{"title"?, "subject"?, "author"?, "keywords"?, "comments"?, "category"?, "custom"?: {name: string | null (removes)}}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L154)

  ````{"title"?, "subject"?, "author"?, "keywords"?, "comments"?, "category"?, "custom"?: {name: string | {"value": string, "linkTarget"?: string | null} | null (removes)}}; text values and bookmark targets are at most 1 MiB; a string keeps an existing target, an object replaces it (omitted/null target unlinks)````


#### `file.protect`

**สถานะ 2026-12-25** ต่างโดยตั้งใจ `none` หยุดการป้องกันเมื่อไม่มีรหัสผ่าน คงพฤติกรรมเดิมไว้ ส่วน `stop` อยู่ที่ `review.restrict`

ตรวจการรับและใช้ค่า `stop` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L392)

  ````{"mode": "none|readOnly|comments|trackedChanges"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L74)

  ````{"mode": "none|readOnly|comments|trackedChanges"} (starting enforcement; "none" doesn't stop a protected document — use review.restrict {"stop": true})````


#### `file.recover`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `reclaimBackups` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L415)

  ````{"restore"?: recoveryId, "discard"?: recoveryId, "refresh"?: true}; desktop only````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L126)

  ````{"restore"?: recoveryId, "discard"?: recoveryId, "reclaimBackups"?: true, "refresh"?: true}; desktop only; returns {enabled,busy,documents,retainedBackupCount,error}; restore loads asynchronously without a file path````


#### `file.rename`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L31)

  ````{"name": string (document name without its extension)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L90)

  ````{"name": string (document name; its extension is kept, so the name may be given with or without it)}````


#### `file.save`

**สถานะ 2026-12-25** ต่างโดยตั้งใจ รับ `flattenRadioControls` แต่ไม่มีผล เพราะ Doc4Me ไม่มี radio group

ตรวจการรับและใช้ค่า `copy`, `flattenRadioControls`, `format`, `ifUnchanged`, `metricFontNotices`, `strict` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L47)

  ````{"path"?: string, "password"?: string (encrypt this and later saves with it, as file.encrypt does), "markup"?: bool (Print Markup for a PDF, PNG, HTML, Markdown or text copy: comments shown; default file.printMarkup)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L96)

  ````{"path"?: string (required with `copy`), "password"?: string (encrypt this and later saves with it, as file.encrypt does), "markup"?: bool (Print Markup for a PDF, PNG, HTML, Markdown or text copy: comments shown; default file.printMarkup), "format"?: "wordml2003" (an .xml file as a Word 2003 XML Document) | "flatopc" (as a Word XML Document, the default; saving over a Word 2003 XML file keeps that format), "strict"?: bool (a .pdf or .png only: refuse, writing nothing, if a character can't be drawn or a picture is missing; see file.strictReport), "metricFontNotices"?: bool (for a native PDF save, include the output's [core family, drawn family] pairs in the result), "copy"?: bool (write a copy at `path`, as File › Export does: the document keeps its own file, unsaved changes and save stamps; not with `password`), "flattenRadioControls"?: bool (a Word package copy only: a document with radio groups, which Word and RTF files cannot keep editable, is refused unless this and `copy` are both set; the copy then holds locked labels. An .xml or .rtf file is always refused), "ifUnchanged"?: bool (AutoSave: refuse, writing nothing, if the document's own file was changed or removed by another program since it was opened or saved here)}````


#### `file.saveAs`

**สถานะ 2026-12-25** ต่างโดยตั้งใจ รับ `flattenRadioControls` แต่ไม่มีผล เพราะ Doc4Me ไม่มี radio group

ตรวจการรับและใช้ค่า `copy`, `flattenRadioControls`, `format`, `strict` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L51)

  ````{"path": string, "password"?: string, "markup"?: bool (as file.save)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L100)

  ````{"path": string, "password"?: string, "markup"?: bool, "format"?: string (as file.save), "strict"?: bool (as file.save), "copy"?: bool (as file.save), "flattenRadioControls"?: bool (as file.save: needed with `copy` to save radio groups to a Word package as locked labels)}````


#### `file.strictReport`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 5 และเทสต์สัญญาทั้งเก่าและใหม่ เทสต์ผลลัพธ์ ไฟล์ต้นฉบับ งานที่ยังไม่บันทึก และการยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/file.rs#L57)

  ````{"page"?: n (1-based), "markup"?: bool} — reports missing glyphs and unreadable pictures````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/file.rs#L123)

  ````{"markup"?: bool (as file.exportPdf), "page"?: n (1-based: check that page of the page image file.exportPng writes; omit for every page of a PDF)} → {"schema": 1, "strict": "passed" | "failed", "missing_glyphs": [{"cp": "U+2D30", "count": n}], "missing_pictures": [{"part", "source_part": the story part it is in (word/header2.xml; background, body, header, footer, text box or "" where unknown), "reason": "missing_part" | "external_target" | "link_only" | "undecodable" | "unsupported_format"}], "truncated": bool (either list was cut at 256 entries), "total_missing_glyphs": n (distinct, past the cap too), "total_missing_pictures": n (past the cap too), "glyphs_truncated": bool, "pictures_truncated": bool}````


### font (1 รายการ)

#### `font.missing`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/font.rs#L22)

  ````{} → {"missing": [{"font": string, "shownAs": [string], "metricCompatible": bool, "download"?: object}]} — fonts absent from the current layout````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/font.rs#L26)

  ````{} → {"missing": [{"font": string, "shownAs": [string] (the families drawn instead), "metricCompatible": bool (its substitute measures like the font), "download"?: {"name": string, "publisher": string, "url": string, "restricted": bool (the publisher limits who may use it: check its licence terms)} (its publisher's download page, when it offers the font at no charge)}]} — the text the current view shows````


### format (4 รายการ)

#### `format.highlight`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 2 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบคุณสมบัติ run ของช่วงเป้าหมาย ช่วงรอบข้าง ค่าเริ่มต้นและ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/format.rs#L128)

  ````{"color": "yellow|brightGreen|turquoise|pink|blue|red|darkBlue|teal|green|violet|darkRed|darkYellow|gray50|gray25|black|none"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/format.rs#L158)

  ````{"color"?: "yellow|brightGreen|turquoise|pink|blue|red|darkBlue|teal|green|violet|darkRed|darkYellow|gray50|gray25|black|none"} (explicit colour sets it; omitted toggles the last chosen colour, initially yellow)````


#### `format.set`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบคุณสมบัติ run ของช่วงเป้าหมาย ช่วงรอบข้าง ค่าเริ่มต้นและ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/format.rs#L163)

  ````{"props": CharProps, "clear"?: ["shading"|"border"|"underlineColor"]}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/format.rs#L202)

  ````{"props": CharProps}````


#### `format.setDefault`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `scope` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบคุณสมบัติ run ของช่วงเป้าหมาย ช่วงรอบข้าง ค่าเริ่มต้นและ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/defaults.rs#L14)

  ````{"props": CharProps} — saved for new blank documents````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/defaults.rs#L22)

  ````{"props": CharProps (as format.set; text language is left out), "scope"?: "document" (this document only) | "new" (this document and all new documents based on the Normal template; the default)} — the document's default character formatting and the Normal style's````


#### `format.underlineColor`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบคุณสมบัติ run ของช่วงเป้าหมาย ช่วงรอบข้าง ค่าเริ่มต้นและ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/format.rs#L58)

  ````{"color": "RRGGBB" | "auto"} (auto follows the text colour)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/format.rs#L156)

  ````{"color": "RRGGBB" | "auto"} (the underline's own colour; "auto" follows the text colour)````


### insert (12 รายการ)

#### `insert.autoText`

**สถานะ 2026-12-25** ปิดแล้ว นำเข้าและส่งออก glossary แบบ OOXML ตรวจด้วย `document_building_blocks_are_a_word_glossary` และเทสต์ใน `docx/src/glossary.rs`

ทำตามงานลำดับ 10 และเทสต์สัญญาทั้งเก่าและใหม่ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L466)

  ````{"save"?: name, "insert"?: name}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L174)

  ````{"save"?: name, "in"?: "document", "insert"?: name, "delete"?: name} → {"parts": names, "document": the document's AutoText}````


#### `insert.createFooter`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L76)

  ````{"page"?: number (0-based; default: the caret's section)} → {story}; creates the page's footer if missing and enters it````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L83)

  ````{"page"?: number (0-based; default: the caret's section)} — the footer that page shows, created if it has none, with the caret in it````


#### `insert.createHeader`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L74)

  ````{"page"?: number (0-based; default: the caret's section)} → {story}; creates the page's header if missing and enters it````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L81)

  ````{"page"?: number (0-based; default: the caret's section)} — the header that page shows, created if it has none, with the caret in it````


#### `insert.crossReference`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/citations.rs#L351)

  ````{"to": "heading|bookmark|figure|table", "target": string (text / name / number), "show"?: "text|page|number|aboveBelow"} or {} to list targets````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/citations.rs#L92)

  ````{"to": "heading|bookmark|figure|table|equation|label:<Name> (a caption label of your own)", "target": string (text / name / number), "show"?: "text|page|number|aboveBelow"} or {} to list targets````


#### `insert.dateTime`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `language` แล้วเพิ่มเฉพาะส่วนที่ยังขาด บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L107)

  ````{"format"?: "M/d/yyyy", "update"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L125)

  ````{"format"?: "M/d/yyyy", "update"?: bool, "language"?: "en-US|pt-BR"}````


#### `insert.dropCap`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `distance`, `font`, `keep`, `position` แล้วเพิ่มเฉพาะส่วนที่ยังขาด บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L127)

  ````{"lines"?: n (0 = none)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L135)

  ````{"position"?: "none"|"dropped"|"margin" (default dropped), "lines"?: 1..10 (default 3; 0 = none), "distance"?: pt from the text (0..1584, default 0), "font"?: family (omit for the text's font), "keep"?: bool (true: each selected paragraph that has a drop cap keeps its own lines, distance and font unless given here)}````


#### `insert.editFooter`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L72)

  ````{"page"?: number (0-based; default: the caret's section)} → {story}; enters the footer shown on that page, creating it if missing````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L78)

  ````{"page"?: number (0-based: the footer that page shows, created if it has none)}````


#### `insert.editHeader`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L70)

  ````{"page"?: number (0-based; default: the caret's section)} → {story}; enters the header shown on that page, creating it if missing````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L75)

  ````{"page"?: number (0-based: the header that page shows, created if it has none)}````


#### `insert.link`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/insert.rs#L53)

  ````{"url"?: string} | {"bookmark": name} | {"heading": body block} | {"top": true}, "text"?: string (a web link or a place in this document)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/insert.rs#L57)

  ````{"url": string} | {"bookmark": name} | {"heading": block (see link.targets)} | {"top": true}, "text"?: string (Place in This Document: a bookmark, a heading or the top of the document); for every target, the result has a "warning" when a selection keeps its own text instead of "text"````


#### `insert.quickParts`

**สถานะ 2026-12-25** ปิดแล้ว นำเข้าและส่งออก glossary แบบ OOXML ตรวจด้วย `document_building_blocks_are_a_word_glossary` และเทสต์ใน `docx/src/glossary.rs`

ทำตามงานลำดับ 10 และเทสต์สัญญาทั้งเก่าและใหม่ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L463)

  ````{"save"?: name (from the selection), "insert"?: name, "delete"?: name} → list````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L171)

  ````{"save"?: name (from the selection), "in"?: "document" (save into the document's own building blocks, kept in its file; else this session's), "insert"?: name, "delete"?: name} → {"parts": names (this session's, then the document's Quick Parts), "document": the document's Quick Parts}````


#### `insert.spreadsheet`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `header`, `style`, `values` แล้วเพิ่มเฉพาะส่วนที่ยังขาด บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L518)

  ````{"csv"?: string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L226)

  ````{"csv"?: string, "values"?: [[cell, …], …] (rows of equal length, at most 1000 rows × 63 columns; wins over csv), "header"?: bool (first row repeats on each page), "style"?: table style name (GridTable1Light if present, otherwise the standard insert-table style)}````


#### `insert.wordArt`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ บันทึก DOCX เปิดกลับ ตรวจเนื้อหา รูปแบบ ตำแหน่ง และ Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/wordart.rs#L22)

  ````{"text"?: string, "style"?: WordArt style id (see format.textEffects), "transform"?: "textArchUp"|"textArchDown"|"textCircle"|"textWave1"|… (a DrawingML preset text warp)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/wordart.rs#L22)

  ````{"text"?: string, "style"?: Decorative Text style id (see format.textEffects), "transform"?: "textArchUp"|"textArchDown"|"textCircle"|"textWave1"|… (a DrawingML preset text warp)}````


### layout (10 รายการ)

#### `layout.columns`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 8 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L36)

  ````{"count": 1-12, "space"?: pt, "separator"?: bool, "preset"?: "left|right", "widths"?: [[width pt, space after pt], …] (unequal columns; sets the count), "apply"?: "section|document|forward"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L29)

  ````{"count": 1-12, "space"?: pt, "separator"?: bool, "preset"?: "left|right", "widths"?: [[width pt, space after pt], …] (unequal columns; sets the count), "apply"?: "section|document|forward|selection"} (default: selection when text is selected in the main text — section breaks around it — else section)````


#### `layout.differentFirstPage`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L98)

  ````{"value"?: bool (default: toggle)} — the section being edited (or the caret's)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L68)

  ````—````


#### `layout.differentOddEven`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L106)

  ````{"value"?: bool (default: toggle)} — the whole document````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L72)

  ````—````


#### `layout.fitOnePage`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 4 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L33)

  ````{"maxDeltaPt"?: points (0–3), "stepPt"?: points (0.25–1), "adjustSpacing"?: bool} — reduce the print page count by one````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L43)

  ````{"maxDeltaPt"?: pt (default: 2.0), "stepPt"?: pt (default: the built-in discrete candidate table; when given, up to 20 fine steps), "adjustSpacing"?: bool (default: true)}````


#### `layout.linkToPrevious`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L535)

  ````{"value"?: bool (true: use the previous section's; false: give this section its own copy; default: toggle), "footer"?: bool (default: what the caret is in, else the header), "section"?: n (0-based; default: the section being edited, else the caret's)} → {linked, section, story}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L248)

  ````{"footer"?: bool} (refused in the first section, which has none before it)````


#### `layout.pageNumberFormat`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L113)

  ````{"format"?: "decimal|lowerRoman|upperRoman|lowerLetter|upperLetter|thaiNumbers|thaiLetters|…", "start"?: n|null (null: continue from previous section), "continue"?: bool} — left out stays; no parameters returns the section being edited````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L76)

  ````{"format"?: "decimal|lowerRoman|upperRoman|lowerLetter|upperLetter", "start"?: n | null} ("start" left out: the numbering keeps its start; null: the pages number on from the section before; a number: numbering starts there)````


#### `layout.pageSetup`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L73)

  ````{"section"?: SectionProps}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L45)

  ````{"section"?: SectionProps} (replaces the whole section, headers and footers included; checked like Size, Margins, Columns, Line Numbers, Footnotes and Page Borders: non-finite numbers and margins that leave no room for text are refused; negative marginTop/marginBottom are kept as exact margins and counted by their magnitude while negative marginLeft/marginRight clamp to 0; page sides 7.2–1584 pt, 1–12 columns with 0–300 pt gaps, header/footer/gutter 0–1584 pt, page border width 0.25–6 pt and distance 0–31 pt, note start 1–32767, line numbers start 1–32767, countBy 1–100, distance 0–1584 pt are clamped)````


#### `layout.setDefault`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `scope` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/defaults.rs#L20)

  ````{"section"?: SectionProps} — saves the current section, or the supplied section, for new blank documents````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/defaults.rs#L26)

  ````{"scope"?: "document" (this document only) | "new" (this document and all new documents based on the Normal template; the default)} — the caret's section's paper, orientation, margins, header and footer distance, vertical alignment and different first page, and the document's different odd and even pages and mirrored margins, for new documents ("document" changes nothing: Page Setup's OK already did)````


#### `layout.size`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L35)

  ````{"name"?: "Letter|Legal|A4|…", "width"?: pt, "height"?: pt}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L28)

  ````{"name"?: "Letter|Legal|A4|…", "width"?: pt, "height"?: pt} (each side clamped to 7.2–1584 pt, 0.1–22 in; the section keeps its orientation)````


#### `layout.verticalAlign`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `value` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ section, layout พิมพ์ และ Undo ด้วยเอกสารหลายหน้า

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/page.rs#L82)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/page.rs#L55)

  ````{"value": "top|center|justify|bottom"} (also both|justified; anything else is top). Justified shares each page's spare room between its paragraphs and tables````


### list (3 รายการ)

#### `list.define`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/lists.rs#L20)

  ````{"levels": [{"format"?: "decimal|lowerLetter|upperLetter|lowerRoman|upperRoman|decimalZero|ordinal|bullet|none", "text"?: "%1.%2." (%n = level n's number; the bullet character for bullet), "start"?: n, "restartAfter"?: 0-8 (0 = never; omit = the level above), "style"?: paragraph style linked to the level | null, "align"?: "left|center|right", "alignedAt"?: pt, "indentAt"?: pt, "follow"?: "tab|space|nothing", "tabAt"?: pt | null, "font"?: string | null, "bold"?: bool, "italic"?: bool, "size"?: pt | null, "underline"?: bool, "color"?: "RRGGBB" | null, "legal"?: bool}, …] (index = level, up to 9; fields left out keep the base list's), "num"?: list id to change in place (default: a new list), "apply"?: bool (default true: number the selected paragraphs), "name"?: string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/lists.rs#L21)

  ````{"levels": [{"format"?: "decimal|lowerLetter|upperLetter|lowerRoman|upperRoman|decimalZero|ordinal|bullet|none", "text"?: "%1.%2." (%n = level n's number; the bullet character for bullet), "start"?: n, "restartAfter"?: 0-8 (0 = never; omit = the level above), "style"?: paragraph style linked to the level | null, "align"?: "left|center|right", "alignedAt"?: pt, "indentAt"?: pt, "follow"?: "tab|space|nothing", "tabAt"?: pt | null, "font"?: string | null, "bold"?: bool, "italic"?: bool, "color"?: "RRGGBB" | null, "legal"?: bool}, …] (index = level, up to 9; fields left out keep the base list's), "num"?: non-negative 32-bit JSON integer list id to change in place (default: a new list), "apply"?: bool (default true: number the selected paragraphs), "name"?: string}````


#### `list.get`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/lists.rs#L23)

  ````{"num"?: list id (default: the caret's list)} → {"num", "levels": [as list.define]}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/lists.rs#L24)

  ````{"num"?: non-negative 32-bit JSON integer list id (default: the caret's list)} → {"num", "levels": [as list.define]}````


#### `list.multilevelPreset`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/lists.rs#L26)

  ````{"preset": "headings" | "article" | "outlineHeadings" | "chapter"} — a new list linked to Heading 1–9````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/lists.rs#L27)

  ````{"preset": "headings" (1 / 1.1 / 1.1.1) | "article" (Article I. / Section 1.01 / (a)) | "outlineHeadings" (I. / A. / 1.) | "chapter" (Chapter 1, lower levels unnumbered)} — a new list whose nine levels are linked to Heading 1–9: every paragraph in those styles is numbered, selected paragraphs already in a Heading style keep it, and any other selected paragraph becomes Heading 1 (the first level)````


### mailings (8 รายการ)

#### `mailings.editRecipients`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L68)

  ````{"rows"?: [{field: value}] | [[value]], "fields"?: [string]}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L78)

  ````{"rows"?: [{field: value}] | [[value]], "fields"?: [string]} (no params: the list as {headers, rows (every record), records (how many merge), rules, sort})````


#### `mailings.filterRecipients`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L190)

  ````{"rules"?: [{"field": string, "op": "equal|notEqual|less|greater|lessOrEqual|greaterOrEqual|blank|notBlank|contains|notContains", "value"?: string, "join"?: "and|or"}], "sort"?: [{"field": string, "descending"?: bool}]} (Doc4Me-compatible Filter and Sort command)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L101)

  ````{"rules"?: [{"field": string, "op": "equal|notEqual|less|greater|lessOrEqual|greaterOrEqual|blank|notBlank|contains|notContains", "value"?: string, "join"?: "and|or" (with the rule before; And binds tighter)}], "sort"?: [{"field": string, "descending"?: bool}]} (replaces the filter; `sort` too when given; `sort` also accepts a field name, one key object or null; array entries may also be field names; {} clears both). Preview, Finish & Merge and labels use only the matching records, in sort order````


#### `mailings.findRecipient`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `text` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L137)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L186)

  ````{"text": string}````


#### `mailings.finish`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L161)

  ````{"path"?: string (save the merged document), "from"?: n, "to"?: n, "records"?: "all|current", "current"?: bool (only the record Preview Results shows), "blankLines"?: bool (default false: a paragraph whose merge fields came out empty, with nothing else in it, is left out — Word's "Don't print blank lines when data fields are empty")}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L206)

  ````{"path"?: string (save the merged document), "records"?: "all|current" (current: the previewed record; default all, or from/to), "from"?: n, "to"?: n (record numbers, 1 = the first)}````


#### `mailings.labels`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L206)

  ````{"text"?: string, "product"?: "letter-3x10|letter-2x10|letter-2x7|letter-2x5|letter-4x20|a4-3x7|a4-2x7|a4-3x8|a4-2x4", "rows"?: n, "cols"?: n, "fromRecipients"?: bool, "single"?: {"row": n, "col": n}}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L225)

  ````{"text"?: string, "product"?: "letter-3x10|letter-2x10|letter-2x7|letter-2x5|letter-4x20|a4-3x7|a4-2x7|a4-3x8|a4-2x4", "rows"?: n, "cols"?: n, "fromRecipients"?: bool (one label per selected recipient, continuing across sheets), "single"?: {"row": n, "col": n}}````


#### `mailings.printDocuments`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L176)

  ````{"from"?: n, "to"?: n, "records"?: "all|current", "current"?: bool, "blankLines"?: bool} — merge and open Print````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L210)

  ````{"records"?: "all|current", "from"?: n, "to"?: n} (merges into a new document, as Finish & Merge does, and opens Print for it)````


#### `mailings.recipients`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `encoding` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L55)

  ````{"csv"?: string, "path"?: string (.csv/.tsv/.txt, or a .xlsx/.xlsm/.ods workbook), "data"?: base64 (a file's bytes, as for path), "sheet"?: name | number (1 = first; a workbook with several sheets and no sheet answers {"sheets": [...], "chooseSheet": true} and loads nothing), "headers"?: bool (default true: the first non-blank row names the fields; false: fields are Column 1…N), "rows"?: [{field: value}] | [[value]], "fields"?: [string] (column order; required with array rows), "headerSource"?: path | "headerFields"?: [string] (Header Options: the field names, from a header source's first row or listed; every data row is then a record)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L75)

  ````{"csv"?: string, "path"?: string (.csv/.tsv/.txt, or a .xlsx/.xlsm/.xls/.ods workbook), "data"?: base64 (a file's bytes, as for path), "encoding"?: string (a text list's encoding, e.g. "gbk", "big5", "shift_jis", "utf-16le"; default: detected), "sheet"?: name | number (1 = first; a workbook with several sheets and no sheet answers {"sheets": [...], "chooseSheet": true} and loads nothing), "headers"?: bool (default true: the first non-blank row names the fields; false: fields are Column 1…N), "rows"?: [{field: value}] | [[value]], "fields"?: [string] (column order; required with array rows)}````


#### `mailings.sortRecipients`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบแถวผู้รับ ผล merge และสถานะงานที่ยังไม่บันทึกเมื่อยกเลิก

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/mailings.rs#L193)

  ````{"sort"?: [{"field": string, "descending"?: bool}]} | {"field": string, "descending"?: bool} (keeps the current filter)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/mailings.rs#L116)

  ````{"sort"?: [{"field": string, "descending"?: bool}]} | {"field": string, "descending"?: bool} (`sort` also accepts a field name, one key object or null; array entries may also be field names; no params: the list's own order)````


### object (1 รายการ)

#### `object.saveEmbedded`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L316)

  ````{"path": string} — write the file carried by the selected embedded object````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L63)

  ````{"path"?: string} → {saved, path?, name (the file's own name, as `oleObject1.xlsx`), part?, bytes?} (the file the selected embedded object holds, as it is stored in the document; without a path the app asks where to save it; refused for a linked object, an object kept in OLE storage, an object in an OpenDocument file, or a picture that holds no file, and for a path that is an open document's file by any name)````


### para (8 รายการ)

#### `para.align`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L27)

  ````{"value": "left|center|right|justify|distribute|thaiDistribute (as seen on the page) | start|end (reading direction)"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L43)

  ````{"value": "left|center|right|justify|distribute (as seen on the page) | start|end (reading direction)"}````


#### `para.borders`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L158)

  ````{"kind": "bottom|top|left|right|none|all|outside|inside|horizontalLine", "width"?: pt, "color"?: "RRGGBB", "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave", "sides"?: Sides} where Sides = {"top"|"left"|"bottom"|"right"|"between": {"style"?, "width"?: pt, "color"?: "RRGGBB"} | null}: exactly these sides (others off), instead of `kind`````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L218)

  ````{"kind": "bottom|top|left|right|none|all|outside|inside|horizontalLine", "width"?: pt, "color"?: "RRGGBB", "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave", "sides"?: Sides} where Sides = {"top"|"left"|"bottom"|"right"|"between": {"style"?, "width"?: pt, "color"?: "RRGGBB"} | null}: exactly these sides (others off), instead of `kind` (with whole table cells selected, `kind` borders the cells as a block instead of their paragraphs)````


#### `para.defineBullet`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L601)

  ````{"char"?: one character (default ★), "font"?: family (empty = paragraph font), "size"?: pt, "bold"?: bool, "italic"?: bool, "color"?: "RRGGBB" | "auto", "align"?: "left|center|right"} (extended settings create a private list; char-only calls keep their existing toggle behavior)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L340)

  ````{"char"?: one character (default ★), "font"?: family (the bullet's own font; "" = the text's), "size"?: pt, "bold"?: bool, "italic"?: bool, "color"?: "RRGGBB" | "auto", "align"?: "left|center|right"} (the selected paragraphs get a list of their own; each keeps its level)````


#### `para.numbering`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L131)

  ````{"kind"?: "numbered|numberedParen|upperLetter|lowerLetter|lowerRoman|outline|thaiNumbers|thaiLetters|thaiCounting", "off"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L172)

  ````{"kind"?: "numbered|numberedParen|outline|upperLetter|lowerLetter|lowerLetterDot|lowerRoman", "off"?: bool}````


#### `para.set`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `align`, `left`, `onPage`, `right` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L184)

  ````{"props": ParaProps}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L244)

  ````{"props": ParaProps, "onPage"?: {"align"?: "left|center|right|justify|distribute", "left"?: pt, "right"?: pt} (alignment and indents as seen on the page: each paragraph's own direction, after `props`, says which edge is its start)}````


#### `para.setDefault`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `scope` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/defaults.rs#L17)

  ````{"props": ParaProps} — saved for new blank documents````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/defaults.rs#L24)

  ````{"props": ParaProps (as para.set), "scope"?: "document" (this document only) | "new" (this document and all new documents based on the Normal template; the default)} — the document's default paragraph formatting and the Normal style's````


#### `para.shading`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `paragraph` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L153)

  ````{"color": "RRGGBB" | null}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L197)

  ````{"color": "RRGGBB" | null, "paragraph"?: bool} (text selected inside one paragraph is shaded itself, as in Word; otherwise in a table the selected cells are shaded; `paragraph: true` shades the paragraphs instead, as Borders and Shading › Apply to: Paragraph)````


#### `para.spacing`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `afterAuto`, `beforeAuto` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L88)

  ````{"before"?: pt, "after"?: pt}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L103)

  ````{"before"?: pt, "after"?: pt, "beforeAuto"?: bool, "afterAuto"?: bool (automatic, HTML-style spacing: 14 pt)}````


### picture (5 รายการ)

#### `picture.border`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ ใช้ภาพเดียวกัน เทียบคุณสมบัติ การเรนเดอร์ และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L353)

  ````{"color"?: "RRGGBB", "width"?: px}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L219)

  ````{"color"?: "RRGGBB", "width"?: px} (replaces the picture's border)````


#### `picture.crop`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ ใช้ภาพเดียวกัน เทียบคุณสมบัติ การเรนเดอร์ และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L175)

  ````{"left"?, "top"?, "right"?, "bottom"? (fractions 0–0.45), "width"?: pt, "height"?: pt (new display size in the same undo step)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L48)

  ````{"left"?, "top"?, "right"?, "bottom"? (fractions of the source 0–0.95; the two sides of an axis keep at least 5% between them; a side left out is uncropped), "width"?: pt, "height"?: pt (the new display size, in the same undo step; a floating picture also moves by what a left/top crop trims, so the visible part stays put)}````


#### `picture.effects`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ ใช้ภาพเดียวกัน เทียบคุณสมบัติ การเรนเดอร์ และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L260)

  ````{"effect": "blur|sharpen|invert|posterize|pixelate"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L126)

  ````{"effect": "blur|sharpen|invert|posterize|pixelate|none"} (replaces the picture's effect)````


#### `picture.size`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `original` แล้วเพิ่มเฉพาะส่วนที่ยังขาด ใช้ภาพเดียวกัน เทียบคุณสมบัติ การเรนเดอร์ และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L161)

  ````{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "scale"?: percent}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L43)

  ````{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "scale"?: percent, "original"?: bool} (scale: of the current size, or with original of the picture's original size, its pixels at 96 ppi less what is cropped; original alone restores that size; one side alone keeps the proportions unless lockAspect is false; 1–4000 pt: when the proportions are kept (from the original, or with both sides having a length), a side past 4000 pt shrinks the other with it; a side the call leaves as it was keeps its size, a straight line's 0 too)````


#### `picture.style`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ ใช้ภาพเดียวกัน เทียบคุณสมบัติ การเรนเดอร์ และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L347)

  ````{"style": "simpleFrame|thickFrame|rounded|softEdge|shadow"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L207)

  ````{"style": "simpleFrame|thickFrame|rounded|softEdge|shadow"} (replaces the picture's style and border)````


### proof (3 รายการ)

#### `proof.installPack`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 6 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบผลลัพธ์และสถานะบน headless/desktop ทั้งเมื่อติดตั้งและไม่มีพจนานุกรม

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/packs.rs#L24)

  ````{"locale": string, "folder": absolute local folder containing a matching Hunspell .aff and .dic pair and optional hyphenation.pat}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/packs.rs#L16)

  ````{"locale": string (a pack's locale from proof.packs, like nl or pt-pt)} — downloads, verifies (sha256) and installs it; spelling and hyphenation in that language use it at once. Needs downloading on (only the person in the app can turn it on). Opens nothing. In the app it runs in the background and returns {"started": true}: follow it with proof.packs ("installing", then "installed" or "errors"); elsewhere it returns when installed.````


#### `proof.packs`

**สถานะ 2026-12-25** ปิดแล้ว รายงาน `languages` ตรวจด้วย `your_languages_say_how_each_is_proofed` ส่วน `index_override` เป็น null เสมอเพราะ Doc4Me ใช้รายการที่ตรึงไว้เท่านั้น

ทำตามงานลำดับ 6 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบผลลัพธ์และสถานะบน headless/desktop ทั้งเมื่อติดตั้งและไม่มีพจนานุกรม

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/packs.rs#L9)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/packs.rs#L13)

  ````{"refresh"?: bool (fetch the pinned index again; only while downloading is on; in the app it runs in the background: see "refreshing")} — opens nothing. Returns {"packs": [{"locale", "name", "size" (bytes), "licence" (SPDX), "class", "source" (where the data comes from), "archive" (the download), "spelling", "hyphenation", "installed"}], "languages": [{"tags", "pack", "installed", "size", "proofing" (built_in, installed, own_dictionary, system_dictionary, install, grammar_built_in, not_available), "default"}] (Options › Language › Your languages), "installed": [{"locale", "name", "licence"}], "installing": [{"locale", "done", "total"} (bytes)], "refreshing": bool, "errors": {locale or "" (the list): message} (the last failure of each), "index_override": string|null (a test index in use instead of the pinned one), "network": bool (downloading on), "available": bool (a font store to install into)}````


#### `proof.removePack`

**สถานะ 2026-12-25** ปิดแล้ว ลบเฉพาะโฟลเดอร์ที่ตัวติดตั้งสร้าง ตรวจด้วย `removing_a_pack_deletes_only_what_was_downloaded`

ทำตามงานลำดับ 6 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบผลลัพธ์และสถานะบน headless/desktop ทั้งเมื่อติดตั้งและไม่มีพจนานุกรม

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/packs.rs#L28)

  ````{"locale": string} — unregister the pack and restore normal dictionary lookup````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/packs.rs#L20)

  ````{"locale": string} — removes the installed pack. Opens nothing.````


### references (7 รายการ)

#### `references.citation`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/citations.rs#L294)

  ````{"tag"?: string, "source"?: Source (added if new), "pages"?: string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/citations.rs#L45)

  ````{"tag"?: string, "source"?: Source (added, or edited when its tag exists, and cited when no tag is given), "pages"?: string}````


#### `references.markCitation`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/citations.rs#L334)

  ````{"entry"?: string (the long citation; default the selection), "short"?: string (the short citation; default the long one), "category"?: 1-16 (default 1, Cases)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/citations.rs#L73)

  ````{"entry"?: string}````


#### `references.sources`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `import` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/citations.rs#L292)

  ````{"add"?: Source, "remove"?: tag} → list````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/citations.rs#L43)

  ````{"add"?: Source, "remove"?: tag, "import"?: path (a Word bibliography file, `b:Sources` / `Sources.xml`)} → list````


#### `references.tableOfAuthorities`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/citations.rs#L345)

  ````{"category"?: 0-16 (0 = All: one table per category in use, each under its name), "passim"?: bool (default true: five or more pages read "passim"), "leader"?: "dot|hyphen|underscore|middleDot|none", "names"?: [16 strings] (headings for the categories the user hasn't renamed, e.g. Word's names in the interface language)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/citations.rs#L84)

  ````—````


#### `references.tableOfFigures`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `pageNumbers`, `tabLeader` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/citations.rs#L327)

  ````{"label"?: string (captions with this label; default Figure), "style"?: string (Options › Style: paragraphs of this style instead), "identifier"?: "A"-"Z" (Options › Table entry fields: TC fields with this \f letter), "includeLabel"?: bool (default true: "Figure 1: …"; false drops the label and number), "pages"?: bool (default true), "rightAlign"?: bool (default true), "leader"?: "dot|hyphen|underscore|middleDot|none"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/citations.rs#L66)

  ````{"label"?: "Figure|Table|Equation" or a caption label of your own, "includeLabel"?: bool, "pageNumbers"?: bool, "rightAlign"?: bool, "tabLeader"?: "dot|hyphen|underscore|none"}````


#### `references.toc`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/references.rs#L14)

  ````{"levels"?: 1-9, "title"?: string, "pageNumbers"?: bool, "rightAlign"?: bool, "tabLeader"?: "dot|hyphen|underscore|none", "hyperlinks"?: bool, "headingStyles"?: bool, "outlineLevels"?: bool, "tcFields"?: bool, "styleLevels"?: {style name: 1-9}} (replaces an existing table; {} updates it)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/references.rs#L38)

  ````{"levels"?: 1-9, "title"?: string (at most 1024 characters), "pageNumbers"?: bool, "rightAlign"?: bool, "tabLeader"?: "dot|hyphen|underscore|none", "hyperlinks"?: bool, "headingStyles"?: bool, "outlineLevels"?: bool, "tcFields"?: bool, "styleLevels"?: {style name: 1-9}} (replaces an existing table; {} updates it)````


#### `references.updateFields`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `all` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ field/citation ตำแหน่งเป้าหมาย และการเปิดกลับ

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/references.rs#L95)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/references.rs#L98)

  ````{"all"?: bool (the body and every header, footer, note and text box, wherever the caret is; default: the story the caret is in)}````


### review (13 รายการ)

#### `review.accept`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `next` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L39)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L53)

  ````{"next"?: bool (then select the next change)}````


#### `review.acceptAll`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `stopTracking` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L37)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L49)

  ````{"stopTracking"?: bool (also turn Track Changes off)}````


#### `review.deleteComment`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `resolved` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L15)

  ````{"id"?: n, "all"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L35)

  ````{"id"?: non-negative 32-bit JSON integer (omit to use the caret), "all"?: bool (every comment), "resolved"?: bool (every resolved comment, with its replies; wins over all)}````


#### `review.editComment`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L14)

  ````{"id": n, "text": string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L32)

  ````{"id": non-negative 32-bit JSON integer, "text": string (at most 10,000 paragraphs)}````


#### `review.language`

**สถานะ 2026-12-25** ต่างโดยตั้งใจ `scope: document` ไม่เปลี่ยนภาษาใน glossary จึงไม่มี `glossarySkipped`

ตรวจการรับและใช้ค่า `glossarySkipped`, `scope` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L632)

  ````{"lang"?: "en-US|en-GB|pl-PL|fr-FR|…" (BCP 47; default en-US), "noProof"?: bool, "detect"?: bool (detect language automatically, a preference), "default"?: bool (also the document's default language)}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L362)

  ````{"lang"?: "en-US|en-GB|pl-PL|fr-FR|…" (BCP 47; default en-US), "noProof"?: bool, "detect"?: bool (detect language automatically, a preference), "default"?: bool (also the document's default and the saved language for future blank documents), "scope"?: "selection" (default) | "document" (every run and paragraph mark of every story: body, headers, footers, notes, comments, text boxes, tables, glossary (skipped while Track Changes and Track Formatting are on); one undo step, selection unchanged; returns the caret, "scope":"document" and "glossarySkipped":true when the glossary was skipped)}````


#### `review.language.preferred`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `preferred` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L635)

  ````{"lang": BCP 47 language tag} — saved for new blank documents without changing the open document````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L365)

  ````{"lang": "en-US|en-GB|pl-PL|nl-NL|…" (BCP 47)} — only the saved default proofing language, what future blank documents are written in, as Options › Language › Set as default does; the open document, the selection and the undo history don't change. Returns {"preferred": tag}.````


#### `review.reject`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `next` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L40)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L55)

  ````{"next"?: bool (then select the next change)}````


#### `review.rejectAll`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `stopTracking` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L38)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L51)

  ````{"stopTracking"?: bool (also turn Track Changes off)}````


#### `review.reply`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L13)

  ````{"id": n, "text": string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L29)

  ````{"id": non-negative 32-bit JSON integer, "text": string}````


#### `review.resolveComment`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `id`, `value` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L16)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L38)

  ````{"id"?: non-negative 32-bit JSON integer (a comment or reply; omit to use the caret), "value"?: bool (omit to toggle the whole thread)}````


#### `review.restrict`

**สถานะ 2026-12-25** ต่างโดยตั้งใจ `none` หยุดการป้องกัน คงพฤติกรรมเดิมไว้

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/protect.rs#L27)

  ````{"mode"?: "none|readOnly|comments|trackedChanges|forms" (start enforcing; "none" stops), "formatting"?: bool (limit formatting to unlocked styles), "lockedStyles"?: [style id or name] (the styles that can't be applied; every other style is unlocked), "password"?: string (set when enforcing; required to stop a password-protected document), "stop"?: bool, "exception"?: "add" (the selection stays editable for everyone) | "remove" (exceptions touching the selection) | "removeAll"} → state````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/protect.rs#L24)

  ````{"mode"?: "none|readOnly|comments|trackedChanges|forms" (editing restriction; use "none" with "formatting": true for formatting-only protection), "formatting"?: bool (limit formatting to unlocked styles), "lockedStyles"?: [style id or name] (the styles that can't be applied; every other style is unlocked), "password"?: string (set when enforcing; required to stop a password-protected document), "stop"?: bool (true: stop protection), "exception"?: "add" (the selection stays editable for everyone) | "remove" (exceptions touching the selection) | "removeAll"} → state````


#### `review.spelling`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `wrap` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L91)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L83)

  ````{"wrap"?: bool (default true; false stops at the end of the current story)}````


#### `review.trackingOptions`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `commentDisplay`, `moveFromColor`, `moveFromMark`, `moveToColor`, `moveToMark`, `trackMoves` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ selection, Track Changes/Comment และ permission ก่อนและหลัง

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/review.rs#L80)

  ````{"comments"?: bool, "ink"?: bool, "insertionsDeletions"?: bool, "formatting"?: bool, "balloons"?: "revisions|inline|commentsAndFormatting", "insertMark"?: "underline|doubleUnderline|bold|italic|strikethrough|colorOnly|none", "insertColor"?: "byAuthor" | "RRGGBB", "deleteMark"?: "strikethrough|doubleStrikethrough|hidden|caret|hash|underline|colorOnly", "deleteColor"?: "byAuthor" | "RRGGBB", "changedLines"?: "outside|left|right|none", "changedLinesColor"?: "auto" | "RRGGBB", "trackFormatting"?: bool} → the options (omit all to read them)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/review.rs#L72)

  ````{"comments"?: bool, "ink"?: bool, "insertionsDeletions"?: bool, "formatting"?: bool, "balloons"?: "revisions|inline|commentsAndFormatting", "commentDisplay"?: "margin|selected", "insertMark"?: "underline|doubleUnderline|bold|italic|strikethrough|colorOnly|none", "insertColor"?: "byAuthor" | "RRGGBB", "deleteMark"?: "strikethrough|doubleStrikethrough|hidden|caret|hash|underline|doubleUnderline|bold|italic|colorOnly|none", "deleteColor"?: "byAuthor" | "RRGGBB", "changedLines"?: "outside|left|right|none", "changedLinesColor"?: "auto" | "RRGGBB", "trackFormatting"?: bool, "moveFromMark"?: (as deleteMark; none = plain text, no colour), "moveFromColor"?: "byAuthor" | "RRGGBB", "moveToMark"?: (as insertMark; none = plain text, no colour), "moveToColor"?: "byAuthor" | "RRGGBB", "trackMoves"?: bool (the document's setting; off = a cut and paste is a deletion and an insertion, not a move)} → the options (omit all to read them)````


### select (6 รายการ)

#### `select.all`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `whole` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ anchor/focus ใน body ตารางและ story อื่น พร้อมตรวจ dirty

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/caret.rs#L59)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/caret.rs#L57)

  ````{"whole"?: bool (default true: select the whole story; false: grow through the cell, row and table first)}````


#### `select.collapse`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `end` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ anchor/focus ใน body ตารางและ story อื่น พร้อมตรวจ dirty

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/caret.rs#L69)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/caret.rs#L70)

  ````{"end"?: bool (default false: collapse to the start; true: to the end)}````


#### `select.dragUnit`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ anchor/focus ใน body ตารางและ story อื่น พร้อมตรวจ dirty

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/caret.rs#L64)

  ````{"unit": "word|sentence|paragraph", "start": Pos, "end": Pos, "pos": Pos}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/caret.rs#L65)

  ````{"unit": "word|sentence|line|paragraph|document", "start": Pos, "end": Pos, "pos": Pos}````


#### `select.line`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `pos` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ anchor/focus ใน body ตารางและ story อื่น พร้อมตรวจ dirty

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/caret.rs#L67)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/caret.rs#L68)

  ````{"pos"?: Pos}````


#### `select.member`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ anchor/focus ใน body ตารางและ story อื่น พร้อมตรวจ dirty

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/canvas.rs#L73)

  ````{"index"?: n|null} — selects a member by index, or clears the member selection````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/canvas.rs#L108)

  ````{"index": n | null} (picks member `index` of the selected drawing canvas on its own: Shape Format, Size, Rotate, Alt Text, Delete, Cut and Copy then act on it, and Move or Resize and Nudge move it inside the canvas; null: the canvas itself again)````


#### `select.similar`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ anchor/focus ใน body ตารางและ story อื่น พร้อมตรวจ dirty

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L645)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L375)

  ````{} → {"runs": n, "ranges": [{"anchor": Pos, "focus": Pos}, …] (at most 500, in document order), "truncated": bool (more runs matched than ranges returned; runs counts them all)}; selects only the first matching run in the current story; ranges refer to the original document; use select.range on each range, applying destructive edits in reverse document order````


### shape (5 รายการ)

#### `shape.connect`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบคุณสมบัติวัตถุ การเรนเดอร์ และ DOCX round-trip

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/connectors.rs#L48)

  ````{"start"?: end, "end"?: end} end: {"path": [..], "off": n, "site"?: n} (glue to that body shape's connection site; nearest one when omitted) | {"x": pt, "y": pt, "page"?: n} (drag the end there: it glues to a shape's site within 12 pt, else stays free there) | null (unglue)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/connectors.rs#L35)

  ````{"start"?: end, "end"?: end} end: {"path": [..], "off": n, "site"?: n} (glue to that body shape's connection site; nearest one when omitted) | {"x": pt, "y": pt, "page"?: n} (drag the end there: it glues to a shape's site within 12 pt, else stays free there) | null (unglue). A plain line's ends only move to points: lines don't glue````


#### `shape.fill`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `angle`, `focus`, `gradient`, `pos`, `rotateWithShape`, `scaled`, `stops`, `tile`, `type` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบคุณสมบัติวัตถุ การเรนเดอร์ และ DOCX round-trip

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L492)

  ````{"color"?: "RRGGBB" | null, "transparency"?: %} (a selected drawing canvas: its background color)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/shape_fill.rs#L20)

  ````{"color": "RRGGBB" | null, "transparency"?: %} | {"gradient": {"stops": [{"pos": %, "color": "RRGGBB", "transparency"?: %}], "type"?: "linear|radial|rectangular|path", "angle"?: deg, "focus"?: [l, t, r, b], "tile"?: [l, t, r, b], "scaled"?: bool, "rotateWithShape"?: bool}} (tile: percent insets of the gradient's area; scaled: a linear angle scaled with the shape; a colour alone keeps the shape's transparency; angle: linear only, 0 = left to right, 90 = top to bottom; focus: percent insets of where a radial, rectangular or path gradient starts; applies to every selected shape, text box and canvas background)````


#### `shape.outline`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `cap` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบคุณสมบัติวัตถุ การเรนเดอร์ และ DOCX round-trip

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L513)

  ````{"color"?: "RRGGBB" | null, "width"?: pt, "transparency"?: %, "dash"?: "solid|dot|dash|longDash|dashDot", "arrowStart"?: bool, "arrowEnd"?: bool} (a selected drawing canvas: its border color and width)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L345)

  ````{"color"?: "RRGGBB" | null, "width"?: pt, "dash"?: "solid|dot|dash|lgDash|dashDot|lgDashDot|lgDashDotDot|sysDash|sysDot|sysDashDot|sysDashDotDot", "cap"?: "flat|rnd|sq"} (a selected drawing canvas: its border)````


#### `shape.rotation`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบคุณสมบัติวัตถุ การเรนเดอร์ และ DOCX round-trip

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L165)

  ````{"degrees": number, "flipH"?: bool, "flipV"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L423)

  ````{"degrees": number, "flipH"?: bool, "flipV"?: bool} (rotates the selected shapes, text boxes, and drawing canvases, or the active text box)````


#### `shape.size`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบคุณสมบัติวัตถุ การเรนเดอร์ และ DOCX round-trip

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/objects.rs#L162)

  ````{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "scale"?: percent}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/objects/specs.rs#L420)

  ````{"width"?: pt, "height"?: pt, "lockAspect"?: bool, "scale"?: percent} (resizes the selected shapes, text boxes, and drawing canvases, or the active text box)````


### smartArt (1 รายการ)

#### `smartArt.colors`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/smart_art.rs#L123)

  ````{"variant": "accent1|accent2|accent3|accent4|accent5|accent6|colorful"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/smart_art.rs#L123)

  ````{"variant": "accent1|accent2|accent3|accent4|accent5|accent6|colorful"} (the items' own colours are dropped)````


### styles (3 รายการ)

#### `styles.addToGallery`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `style`, `value` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L229)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L286)

  ````{"style": string (name or id), "value"?: bool (default true)}````


#### `styles.modify`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/para.rs#L195)

  ````{"style": string, "chr"?: CharProps, "para"?: ParaProps, "name"?: string, "next"?: string, "basedOn"?: style | null, "list"?: {"num"?: id, "kind"?: kind} | null, "listLevel"?: 0..8, "clear"?: ["shading"|"borders"], "resetFormatting"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/para.rs#L253)

  ````{"style": string, "chr"?: CharProps, "para"?: ParaProps (camelCase fields, e.g. "spaceBefore" in points and "pageBreakBefore"), "name"?: string, "next"?: string}````


#### `styles.setDefault`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `scope`, `style` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/defaults.rs#L23)

  ````{} — saves this document's style sheet for new blank documents````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/defaults.rs#L29)

  ````{"style": string (id or name), "scope"?: "document" (this document only) | "new" (this document and all new documents based on the Normal template; the default)} — the style, with the styles it is based on, its next and linked styles and the lists it uses, saved for new documents ("document" changes nothing)````


### table (11 รายการ)

#### `table.borderPainter`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L572)

  ````{"page"?: n, "x0"?, "y0"?, "x1"?, "y1"?: pt, "style"?, "width"?, "color"?, "kind"?, "scope"?} (coordinates paint a nearby edge or straight stroke; without coordinates applies table.borders)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L309)

  ````—````


#### `table.borders`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L60)

  ````{"kind": "all|outside|inside|insideHorizontal|insideVertical|none|top|bottom|left|right", "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave|none", "width"?: pt, "color"?: "RRGGBB", "scope"?: "selection|table"} (an explicit cell selection is respected; without one the legacy default is the whole table)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L99)

  ````{"kind": "all|outside|inside|none|top|bottom|left|right", "width"?: pt, "color"?: "RRGGBB"}````


#### `table.fromText`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 7 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L177)

  ````{"separator"?: "tab|comma"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L230)

  ````{"separator"?: "tab|comma|paragraph|other", "char"?: string (with other), "columns"?: n, "autofit"?: "initial|fixed|contents|window", "width"?: pt (initial column width, 0 = Auto, at most 1584)}````


#### `table.moveDrag`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table_mouse.rs#L51)

  ````{"page": n, "x": pt, "y": pt, "toX": pt, "toY": pt, "reach"?: pt} (a drag from the move handle past a table's top-left corner: the table floats where it's dropped, the text wrapping around it; tables in the main text only)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table_mouse.rs#L54)

  ````{"page": n, "x": pt, "y": pt, "toX": pt, "toY": pt, "reach"?: pt} (a drag from the move handle past a table's top-left corner (top-right in a right-to-left table): the table floats where it's dropped, the text wrapping around it; tables in the main text only)````


#### `table.properties`

**สถานะ 2026-12-25** ข้อความสัญญาตรงกันแล้ว

ตรวจการรับและใช้ค่า `wrapping` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L166)

  ````{"align"?: "left|center|right", "rtl"?: bool, "width"?: pt|null, "widthPct"?: percent, "indent"?: pt, "rowHeight"?: pt|null, "rowHeightRule"?: "atLeast|exact", "allowBreak"?: bool, "headerRow"?: bool, "columnWidth"?: pt, "cellWidth"?: pt|null, "valign"?: "top|center|bottom"} (row, column and cell settings apply to the caret's; without settings it returns the current ones)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L227)

  ````{"align"?: "left|center|right", "rtl"?: bool, "width"?: pt|null, "widthPct"?: percent, "indent"?: pt, "rowHeight"?: pt|null, "rowHeightRule"?: "atLeast|exact", "allowBreak"?: bool, "headerRow"?: bool, "columnWidth"?: pt, "cellWidth"?: pt|null, "valign"?: "top|center|bottom", "wrapping"?: "none|around"} (row, column and cell settings apply to the selected rows, columns and cells, or the caret's; without settings it returns the caret's current ones)````


#### `table.repeatHeader`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L118)

  ````{"value"?: bool} (selected rows; repeated headers must form a prefix at the table's start)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L171)

  ````—````


#### `table.resizeDrag`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table_resize.rs#L30)

  ````{"page": n, "x": pt, "y": pt, "toX": pt, "toY": pt, "shift"?: bool, "ctrl"?: bool, "reach"?: pt} (a mouse drag in page points, 0-based page, starting on a table border or the resize handle: a column border moves (the column to its right gives or takes the difference, so the table keeps its width; with ctrl the columns right of it share it in proportion; with shift, or on the table's right edge, only the column left of it changes); the table's left edge moves a left-aligned table's indent, the first column making up the difference (a centred or right-aligned table keeps its alignment: only the first column changes); with cells of the table selected, a border of theirs moves only in their rows; a row's bottom border sets that row's height; the handle just outside the bottom-right corner scales every column and the rows on that page. `reach` (default 3) is how near the start has to be.)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table_resize.rs#L33)

  ````{"page": n, "x": pt, "y": pt, "toX": pt, "toY": pt, "shift"?: bool, "ctrl"?: bool, "reach"?: pt} (a mouse drag in page points, 0-based page, starting on a table border or the resize handle: a column border moves (the column to its right gives or takes the difference, so the table keeps its width; with ctrl the columns right of it share it in proportion; with shift, or on the table's right edge, only the column left of it changes); the table's left edge moves a left-aligned table's indent, the first column making up the difference (a centred or right-aligned table keeps its alignment: only the first column changes); with cells of the table selected, a border of theirs moves only in their rows; a row's bottom border sets that row's height; the handle just outside the bottom-right corner scales every column and the rows on that page. A right-to-left table's are mirrored: its right edge is its start, the column left of a border makes up the difference, and the handle is past its bottom-left corner. `reach` (default 3) is how near the start has to be.)````


#### `table.selectAt`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `anchorRow`, `extend` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table_mouse.rs#L43)

  ````{"page": n, "x": pt, "y": pt, "toX"?: pt, "toY"?: pt, "add"?: bool, "reach"?: pt} (a click in page points, 0-based page, on a selection area of a table in the caret's story: just above a column selects the column, left of a row the row, along a cell's left edge inside it the cell, the move handle past the top-left corner the table; with toX/toY (a drag) every column, row or cell from there to that point; with `add` (Cmd/Ctrl) a column joins the columns already selected, side by side or not, or leaves them if it was one. `reach` (default 3) is the column borders' resize reach, which the cell areas keep clear of.)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table_mouse.rs#L46)

  ````{"page": n, "x": pt, "y": pt, "toX"?: pt, "toY"?: pt, "reach"?: pt, "extend"?: bool, "anchorRow"?: n} (a click in page points, 0-based page, on a selection area of a table in the caret's story: just above a column selects the column, left of a row the row, along a cell's left edge inside it the cell, the move handle past the top-left corner (top-right in a right-to-left table) the table; with toX/toY (a drag) every column, row or cell from there to that point; the page margin beside a table (its leading side: right for a right-to-left table) is a row area too, and `extend` (Shift+click) on one takes the rows from the selected ones' anchor, or from row `anchorRow` (0-based) when given, so a drag keeps its press's anchor. `reach` (default 3) is the column borders' resize reach, which the cell areas keep clear of.)````


#### `table.sort`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L137)

  ````{"column"?: n, "descending"?: bool, "header"?: bool}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L197)

  ````{"column"?: non-negative JSON integer (0-based, default 0; must name a column in the table), "descending"?: bool, "header"?: bool} (tables with vertically merged cells cannot be sorted)````


#### `table.split`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 7 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L31)

  ````{"columns"?: n}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L70)

  ````{"columns"?: n (2), "rows"?: n (1), "mergeFirst"?: bool (true: several selected cells are merged first)}````


#### `table.toText`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ทำตามงานลำดับ 7 และเทสต์สัญญาทั้งเก่าและใหม่ เทียบ grid, span, ข้อมูลในเซลล์ และ DOCX round-trip รวม selection หลายเซลล์

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/table.rs#L139)

  ````{"separator"?: "tab|comma|paragraph"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/table.rs#L199)

  ````{"separator"?: "tab|comma|paragraph|other", "char"?: string (with other)} (the selected rows, or the whole table)````


### text (2 รายการ)

#### `text.insert`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `paragraphs`, `raw` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบข้อความหนึ่งบรรทัดและหลายบรรทัด รูปแบบ และจำนวน Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/text.rs#L13)

  ````{"text": string}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/text.rs#L29)

  ````{"text": string, "raw"?: bool, "paragraphs"?: bool} (paragraphs: each line a paragraph, one undo step, at most 10000 lines)````


#### `text.typeCode`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบข้อความหนึ่งบรรทัดและหลายบรรทัด รูปแบบ และจำนวน Undo

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/text.rs#L57)

  ````{"code": string (decimal digits), "ansi"?: 874 | 1250–1258, "oem"?: 437 | 737 | 850 | 852 | 857 | 866}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/text.rs#L54)

  ````{"code": string (decimal digits as typed on the keypad, e.g. "0233"), "ansi"?: 874 | 1250–1258 (the leading-0 code page, default 1252), "oem"?: 437 | 737 | 850 | 852 | 857 | 866 (default from the locale)}````


### tools (2 รายการ)

#### `tools.autocorrect`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `addInitialCapsException`, `autoAddInitialCaps`, `boldItalic`, `deleteInitialCapsException`, `doubleSpacePeriod`, `headingStyles`, `tabIndent` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L369)

  ````{"enabled"?: bool (all of AutoCorrect), "replaceText"|"capSentences"|"capCells"|"capDays"|"smartQuotes"|"fractions"|"ordinals"|"dashes"|"links"|"bullets"|"numbering"|"borderLines"?: bool, "autoFormat"?: {"headings"|"lists"|"bullets"|"otherStyles"|"quotes"|"ordinals"|"fractions"|"dashes"|"emphasis"|"links"|"preserveStyles"?: bool} (the AutoFormat tab), "add"?: {"from": string, "to": string} (adds or replaces an entry), "delete"?: string (an entry's "from", built in or added), "addException"?: string, "deleteException"?: string} → options, entries and exceptions````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L49)

  ````{"enabled"?: bool (all of AutoCorrect), "replaceText"|"twoInitialCaps"|"capSentences"|"capCells"|"capDays"|"capsLock"|"smartQuotes"|"fractions"|"ordinals"|"dashes"|"links"|"bullets"|"numbering"|"borderLines"?: bool, "boldItalic"?: bool (*bold* and _italic_ with real formatting; default false), "tabIndent"?: bool (Set left- and first-indent with tabs and backspaces; default false), "headingStyles"?: bool (Built-in Heading styles; default false), "doubleSpacePeriod"?: bool (Add a period with double-space; default false), "autoAddFirstLetter"|"autoAddInitialCaps"?: bool (Automatically add words to the exception lists when an automatic capital is undone; default true), "add"?: {"from": string, "to": string} (adds or replaces an entry), "delete"?: string (an entry's "from", built in or added), "addException"?: string, "deleteException"?: string, "addInitialCapsException"?: string (keeps TWo INitial CApitals, like "IDs"), "deleteInitialCapsException"?: string} → options, entries and exceptions````


#### `tools.search`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เรียกผ่าน entry point ปกติด้วยค่าต่างกันและเทียบผลเอกสาร ผลตอบกลับและข้อผิดพลาด

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/tools.rs#L365)

  ````{"query"?: string} → {matches: [{id, label, location, shortcut}]} (every word in label, location or id; at most 50); no query opens Search Commands````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/tools/specs.rs#L65)

  ````{"query"?: string} → {matches: [{id, label, location, shortcut}]} (every word of the query in the label, location or id; at most 50); no query opens the Search box````


### view (8 รายการ)

#### `view.focus`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `value` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L48)

  ````—````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L70)

  ````{"value"?: bool}````


#### `view.paperColor`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L123)

  ````{"value": "document|green|cream|gray"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L46)

  ````{"value": "document" | "green" | "cream" | "gray"}````


#### `view.sideBySide`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `window` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L181)

  ````{"value"?: bool} (omit to toggle; with one window open, a second one opens to compare with)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L173)

  ````{"value"?: bool, "window"?: id of the other window (optional when one other window is open)}````


#### `view.split`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L156)

  ````{"value"?: bool} (omit to toggle)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L159)

  ````—````


#### `view.stylesPaneDock`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L102)

  ````{"dock"?: "left|right|float"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L134)

  ````{"dock"?: "left" | "right" | "float"}````


#### `view.switchWindows`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

ตรวจการรับและใช้ค่า `id` แล้วเพิ่มเฉพาะส่วนที่ยังขาด เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L191)

  ````{"window": n} (1 is the first window; New Window opens 2, 3…)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L156)

  ````{"id"?: n (make this open document the active one), "window"?: n (make this open window the active one)} → {"documents": [{"id", "title", "path", "dirty", "active"}]} in the order they were opened````


#### `view.syncScroll`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L186)

  ````{"value"?: bool} (omit to toggle; scrolls the windows shown side by side together)````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L180)

  ````{"value"?: bool}````


#### `view.textSmoothing`

**สถานะ 2026-12-25** รับพารามิเตอร์ครบทุกชื่อของ WordCraft แล้ว

เทียบค่าเริ่มต้น ค่าที่อนุญาต ขอบเขต และผลลัพธ์ ถ้าพฤติกรรมตรงกันให้อัปเดตเฉพาะสัญญาที่ประกาศ เทียบผลคำสั่งกับ UI ที่วาดจริง และการเก็บ preference

- [Doc4Me](./doc4me-latest/crates/engine/src/cmd/view.rs#L113)

  ````{"value": "system|grayscale|subpixel"}````

- [WordCraft](https://github.com/storytold/wordcraft/blob/90587517c/crates/engine/src/cmd/view.rs#L56)

  ````{"value": "system" | "grayscale" | "subpixel"}````

