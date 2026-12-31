# ตรวจ Vanilla parity หลังรวมสาขา Vantage 26.4.1

ตรวจจาก [Vantage ก่อนแก้](https://github.com/AtlasSolutionsMC/Vantage/tree/fbf526c8bad6f59d9c85ec5694cfbebee694f13b) ตาม [รายงานเดิม](vanilla-parity-26.4.1-th.md) ใช้ Java Edition 26.4.1 จาก Mojang เป็นเกณฑ์ โดยตรวจ SHA-1 ของ server.jar ได้ `20079a472e74225dc17f924ae69eb7710b372f58` เทียบซอร์สของอีกสามโครงการโดยไม่ได้เปิดเซิร์ฟเวอร์เหล่านั้นเล่นจริง

## ผลที่มีผลต่อการแก้โค้ด

| เรื่อง | หลักฐานและการตัดสินใจ |
|---|---|
| ขอบเขตคิว | ใน Mojang ทั้ง ScheduleCommand และ ServerLevel ใช้คิวของ MinecraftServer ร่วมกัน [Kabocha](https://github.com/ArkFlame/Kabocha/blob/2477ac30b097813fc9b96a9193a8f7015b1500d8/crates/pumpkin-core/src/command/commands/schedule.rs) ตรงกว่า Vantage เดิมที่แยกตามโลกแบบ [Paper 26.4.1](https://github.com/PaperMC/Paper/blob/f882058a08e49c0abfd9f1fd0ee14a55c6c08fd7/paper-server/patches/sources/net/minecraft/server/commands/ScheduleCommand.java.patch) ส่วน [Folia 26.3](https://github.com/PaperMC/Folia/blob/78a3f6279967dbc6dc26f7683e29ab7c35106861/folia-server/minecraft-patches/features/0001-Region-Threading-Base.patch#L7385) ปิดการลงทะเบียนคำสั่งในแพตช์นี้ |
| การทำงานของคิว | ย้ายงานใหม่ไปคิวกลาง คำนวณกำหนดจากอายุโลกต้นทางตาม Vanilla ส่วน Kabocha ใช้ตัวนับ tick ของเซิร์ฟเวอร์ เรียกงานจาก Overworld หลัก ตัดงานซ้ำเฉพาะ ID และเวลาเดียวกัน รักษาลำดับเข้าก่อนออกก่อนเมื่อเวลาเท่ากัน รวมถึงหลังอ่าน scheduled_events.dat |
| ข้อมูลเดิม | งานเก่าใน vantage_settings.dat ยังทำงานในโลกเดิม การแทนที่และล้างครอบคลุมคิวเดิมของโลกที่โหลดอยู่ด้วย ควรสำรองโลกก่อนอัปเกรด ปลั๊กอิน Rust แบบ native ต้องคอมไพล์ใหม่เพราะ Server เปลี่ยนโครงสร้างและ ABI เพิ่มจาก 29 เป็น 30 |
| การสุ่ม | ต่อการอ่านและเขียน random_sequences.dat เข้ากับการเปิดและบันทึกเซิร์ฟเวอร์อีกครั้ง คงวิธีสร้าง seed ของ Vantage เพราะ [Kabocha](https://github.com/ArkFlame/Kabocha/blob/2477ac30b097813fc9b96a9193a8f7015b1500d8/crates/pumpkin-core/src/world/random_sequences.rs) ใช้ DefaultHasher ต่างจาก Mojang |
| เวลา | ตาม TimeCommand และ ServerClockManager ของ Mojang การตั้งเวลาเดิม พักซ้ำ เดินเวลาซ้ำ หรือกำหนดอัตราเดิมต้องแจ้งข้อผิดพลาด Kabocha ยังรับคำสั่งซ้ำ จึงแก้ตาม Mojang โดยตรง ใช้ `/time query day` แทน alias `daytime` เดิม และรับ `gametime` เฉพาะ `/time query gametime` |

## ผลตรวจซ้ำ

ใช้ QueueProbe, StructureProbe และ DataProbe จาก [ภาคผนวก](vanilla-parity-reproduction-26.4.1-th.md) บน Java 25 เทียบกับฟังก์ชัน Rust ของ Vantage

- ลำดับคิวตรง 6/6 กรณี ได้ `A`, `ABCD`, `X`, `A|A`, `B|A` และ `B|A|C` ตามลำดับ
- การลดความถี่การวางโครงสร้างสี่วิธีตรง 26,896/26,896 ตัวอย่าง ผลนี้ครอบคลุมเฉพาะการตัดสินใจเรื่องความถี่
- Java เขียนงานสามรายการที่เวลา 1000, 1000 และ 1001 พร้อมลำดับสุ่ม minecraft:check ที่ seed 4426 และ salt -7 หลัง Java สุ่มสามครั้ง Rust อ่านต่อได้ 620454 แล้วบันทึกกลับ Java อ่านงานครบทั้งสามและสุ่มต่อได้ 275577, 928820, 691425 ตรงกับการรัน Java ล้วน
- ทดสอบในโปรเจกต์ด้วย `cargo test --locked -p pumpkin-core --lib` ดูกรณีข้ามมิติ การรีสตาร์ต และคำสั่งเวลาใน [datapack](../../crates/pumpkin-core/src/data/datapack/mod.rs) และการโหลดคิวใน [scheduler](../../crates/pumpkin-core/src/server/scheduler.rs)
- รอบสุดท้ายของ pumpkin-core ผ่าน 1,925 กรณี ล้มเหลว 0 ข้าม 1 รายการ (TNT benchmark) โดยคอมไพล์ด้วย Cargo แบบ offline แล้วรันไบนารีทดสอบด้วยสองเธรด ผ่านการตรวจ cargo fmt และ git diff --check

## ขอบเขตที่ยังต้องตรวจในเกม

การอ่านซอร์สเรื่อง Critical Hit เมื่อมี Blindness, AI ของ Giant, ฟ้าผ่า, Bad Omen และการไหลของลาวายังไม่พบเหตุให้ย้ายโค้ด Kabocha มาแทน เช่น Giant ของ Vanilla ไม่มีชุดเป้าหมาย AI แบบ Kabocha ส่วนค่าเริ่มต้น Redstone และ Hopper ของ Paper ดูข้อ 8 ในรายงานเดิม

Vanilla เรียกคิวใน ServerLevel.tickTime ส่วน Vantage เรียกหลังโลกอัปเดตเวลาแล้ว ยังต้องวัดลำดับภายใน tick เทียบกับบล็อกและเอนทิตี รวมถึงการใช้ clock ข้ามโลก การเปิด Region Tick ร่วมกับ PatchBukkit, Redstone ข้ามชังก์, Inventory, Recipe Book และผลสร้างชังก์เต็ม ยังไม่มีผล GameTest ครบทุกหัวข้อ

## รายการทดสอบบนเซิร์ฟเวอร์จริง

ใช้สำเนาโลกเดียวกันบน Vanilla และ Vantage พร้อมดาต้าแพ็กที่มีฟังก์ชัน `demo:check` สำหรับเพิ่มคะแนนตัวนับหนึ่งครั้ง

1. ใช้ `/schedule function demo:check 30s` ใน Overworld แล้วใช้ `/schedule clear demo:check` ใน Nether ก่อนครบเวลา ควรล้างได้หนึ่งงานและคะแนนคงเดิม
2. ตั้งงานอีกครั้ง บันทึกและปิดก่อนครบเวลา เปิดใหม่แล้วปล่อยให้ครบกำหนดตาม tick ของโลก คะแนนควรเพิ่มเพียงหนึ่งครั้ง
3. ใช้ `/time pause` สองครั้ง ครั้งที่สองต้องแจ้งว่าพักอยู่แล้ว ตั้งเวลาเป็น 49000 แล้วใช้ `/time query day` และ `/time query day repetition` ควรได้ 1000 และ 2 ตามลำดับ จากนั้นใช้ `/time resume`

เก็บเวอร์ชันเซิร์ฟเวอร์ ดาต้าแพ็ก รายชื่อปลั๊กอิน ค่า Region Tick บันทึกคำสั่ง ผลตอบกลับ คะแนนและ game time ก่อนปิดกับหลังเปิด รวมถึงสำเนา scheduled_events.dat ก่อนและหลังงานทำงาน เพื่อแยกข้อผิดพลาดตอนโหลดออกจากปัญหาลำดับ tick
