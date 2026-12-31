# Vanilla Parity: Vantage และ Kabocha เทียบกับ Minecraft Java 26.4.1

**31 ธันวาคม 2026** · ใช้เซิร์ฟเวอร์ของ Mojang เป็นเกณฑ์สำหรับเกมเพลย์ และเทียบแนวทางของ Paper กับ Folia สำหรับปลั๊กอินและการจัดคิวงาน

Vantage และ Kabocha ให้ผลตรงกับ Vanilla ในข้อมูลพื้นฐานที่ตรวจ รวมถึงการจับคู่ Block State ID กับชนิดบล็อกทั้ง 37,840 สถานะ แต่ยังพบความต่างที่ผู้เล่นและผู้เขียน Data Pack สังเกตได้:

- **การต่อสู้:** โค้ดตัดสิน Critical Hit ของทั้งสองโครงการขาดเงื่อนไขบางข้อ เช่น Blindness ส่วน Giant มีเป้าหมาย AI เพิ่มจาก Vanilla
- **การสุ่ม:** Vantage ให้ผลตรง 320/320 ค่าในการทดสอบ Random Sequence ส่วน Kabocha ตรง 160/320 ค่า ความต่างเกิดเมื่อใช้ชื่อ Sequence ร่วมสร้าง Seed
- **การสร้างโลก:** Kabocha ตรงทุกกรณีที่ตรวจ ส่วน Vantage ให้ผลต่าง 3,370 จาก 6,724 กรณีเมื่อใช้ `Default` กับ `frequency = 0.5` ชุดโครงสร้างมาตรฐานที่ตรวจไม่มีชุดใดใช้เงื่อนไขนี้
- **Redstone:** Vantage ผ่าน GameTest รอบแรก 134/137 กรณีทุกกลุ่มรวมกัน สองกรณีโหลดโครงสร้างทดสอบไม่ได้ อีกกรณีให้ผลต่างที่ Tick 16 เมื่อรันรวมกลุ่ม การเทียบวงจรเดียวกันกับ Vanilla ยังพบความต่างที่ Comparator และ Piston

ยังประเมินความตรงกันทั้งเกมเป็นเปอร์เซ็นต์ไม่ได้ เพราะแต่ละชุดวัดคนละเรื่อง และยังไม่มีผลทดสอบเทียบกันครบทั้ง AI, Combat, Inventory, World Generation และการทำงานข้าม Region

## 1. ขอบเขตและเวอร์ชัน

| โครงการ | รุ่นเกม | จุดอ้างอิง | วิธีตรวจ |
|---|---|---|---|
| Vanilla | 26.4.1 | เซิร์ฟเวอร์ Java ของ Mojang | ตรวจโค้ด อ่าน Registry เรียกฟังก์ชัน Java และรัน GameTest |
| Vantage | 26.4.1 | [a826a8c4b](https://github.com/AtlasSolutionsMC/Vantage/tree/a826a8c4b7e0044c175642d6f70cc1b2d0fd34dd) | ตรวจโค้ดและข้อมูล เรียกฟังก์ชัน Rust และรัน GameTest ด้วย Debug Build ที่มีอยู่ |
| Kabocha | 26.4.1 | [2477ac30b](https://github.com/ArkFlame/Kabocha/tree/2477ac30b097813fc9b96a9193a8f7015b1500d8) | ตรวจโค้ดและข้อมูล เรียกฟังก์ชัน Rust แยกส่วน และตรวจสถานะในตาราง Parity |
| Paper | 26.4.1 | [f882058a08](https://github.com/PaperMC/Paper/tree/f882058a08e49c0abfd9f1fd0ee14a55c6c08fd7) | ตรวจโค้ด ค่าเริ่มต้น และ Patch |
| Folia | 26.3 | [78a3f62](https://github.com/PaperMC/Folia/tree/78a3f6279967dbc6dc26f7683e29ab7c35106861) | ตรวจ Region Threading และ Patch บนฐาน Paper [017191b1](https://github.com/PaperMC/Paper/tree/017191b1a7876578c3f0ad31c424149a3937e3bb) |

**วิธีอ่านผล:** คำว่า “ฐาน” หมายถึง Commit ในตาราง ส่วน “งานระหว่างพัฒนา” หมายถึงสำเนาไฟล์ Vantage ที่แก้ไว้ขณะทดสอบ ยังระบุ Commit ที่ตรงกับ Debug Build ทุกไฟล์ไม่ได้ ผล GameTest ของ Vantage จึงใช้บอกพฤติกรรมของ Build ที่ทดสอบเท่านั้น ยังไม่มีผล GameTest ชุดเดียวกันจาก Kabocha, Paper หรือ Folia

## 2. ข้อมูลเกมและสูตรคำนวณ

เปรียบเทียบข้อมูลที่อ่านจาก Registry และค่าตั้งต้นของ Vanilla กับข้อมูลใน `assets/` ของทั้งสองโครงการ ตัวเลขในตารางคือจำนวนที่ตรงต่อจำนวนที่ตรวจ **ต่อคุณสมบัติ**

| คุณสมบัติ | Kabocha | Vantage |
|---|---:|---:|
| Block ID, สถานะเริ่มต้น, ความแข็ง, การต้านแรงระเบิด, แรงเสียดทาน, ตัวคูณการเคลื่อนที่และการกระโดด, การตอบสนองต่อ Piston | 1,311/1,311 | 1,311/1,311 |
| Block State ID กับชนิดบล็อก, ระดับแสง, รูปร่างการชนในบริบทที่ทดสอบ | 37,840/37,840 | 37,840/37,840 |
| Item ID, จำนวนสูงสุดต่อ Stack, ความทนทาน, สถานะว่ากินได้หรือไม่ | 1,686/1,686 | 1,686/1,686 |
| ค่าอาหารและ Saturation | 44/44 | 44/44 |
| Entity ID, ขนาด, ระดับสายตา, กลุ่ม, ระยะติดตาม และช่วงเวลาส่งข้อมูล | 163/163 | 163/163 |
| ค่า Attribute พื้นฐานราย Entity | 2,648/2,648 | 2,648/2,648 |
| Block Entity Type | 49/49 | 49/49 |
| Sound ID | 2,049/2,049 | 2,049/2,049 |
| ชื่อและค่าเริ่มต้นของ Game Rule ฝั่ง Vanilla | 59/59 | 59/59 |

การตรวจรูปร่างการชนใช้ `EmptyBlockGetter` ที่ `BlockPos.ZERO` จึงยังไม่ครอบคลุมผลจากบล็อกข้างเคียงหรือ Entity ที่กำลังชน ส่วน Kabocha มี `legacy_combat` เพิ่มอีกหนึ่งรายการในข้อมูล Game Rule นอกชุดอ้างอิง 59 รายการ

### ผลจากการเรียกฟังก์ชัน Java และ Rust ด้วยอินพุตเดียวกัน

| การทดสอบ | ขอบเขต | Kabocha | Vantage |
|---|---|---:|---:|
| แรงยิงธนู | ง้าง 0 ถึง 40 Tick เทียบค่าระดับบิตของ `float` | 41/41 | 41/41 |
| สัญญาณ Comparator จากเค้ก | กินไป 0 ถึง 6 ชิ้น | 7/7 | 7/7 |
| จำนวนระลอก Raid | ทุกระดับความยาก | 4/4 | 4/4 |
| จำนวนผู้เล่นที่ต้องนอน | จำนวนผู้เล่น 8 ค่า × เกณฑ์ร้อยละ 8 ค่า รวม 0 และ 101% | 64/64 | 64/64 |
| Chunk ที่มีโอกาสเริ่มสร้างหมู่บ้าน | 4 Seed × 11 × 11 Region, `spacing=34`, `separation=8`, `salt=10387312` | 484/484 | 484/484 |

ผลหมู่บ้านวัดขั้นตอนเลือก Chunk เท่านั้น ยังต้องตรวจ Biome เงื่อนไขการเริ่มสร้าง และบล็อกที่เกิดขึ้นจริงด้วย Chunk Dump

## 3. การสุ่มและการสร้างโลก

### Random Sequence

ใช้ `minecraft:check` และ `sample:treasure` กับ World Seed `4426` และ `-25` และ Salt `-7` และ `0` สลับการใช้ World Seed และ Sequence ID ทุกแบบ รวม 32 ชุด ชุดละ 10 ค่า ในช่วง 1 ถึง 1,000,000 รวมปลายทั้งสองด้าน

| การตั้งค่า | Kabocha | Vantage |
|---|---:|---:|
| ใช้ Sequence ID | 0/160 | 160/160 |
| ไม่ใช้ Sequence ID | 160/160 | 160/160 |
| **รวม** | **160/320** | **320/320** |

ตัวอย่างเมื่อใช้ทั้ง World Seed `4426` และ ID `minecraft:check` กับ Salt `-7`:

| แหล่งที่มา | ค่าที่ 1 | ค่าที่ 2 | ค่าที่ 3 | ค่าที่ 4 | ค่าที่ 5 |
|---|---:|---:|---:|---:|---:|
| Vanilla | 117477 | 528501 | 428499 | 620454 | 275577 |
| Kabocha | 637330 | 178853 | 107768 | 636329 | 125441 |
| Vantage | 117477 | 528501 | 428499 | 620454 | 275577 |

Vantage ส่งชื่อจาก [Random Sequences](../../crates/pumpkin-core/src/world/random_sequences.rs#L64) ไปยัง [`Xoroshiro::from_named_seed`](../../crates/pumpkin-util/src/random/xoroshiro128.rs#L48) ผลนี้ครอบคลุมลำดับตัวเลขหลังตั้งค่า ยังต้องทดสอบการสุ่ม Loot ตลอดเส้นทางและการเก็บสถานะหลังปิดแล้วเปิดเซิร์ฟเวอร์ใหม่

### ความถี่ของโครงสร้าง

ใช้ Seed `4426`, `-25`, `0`, `19874387512` และพิกัด Chunk ทั้งแกน X และ Z ตั้งแต่ `-20` ถึง `20` รวม 6,724 ตำแหน่งต่อวิธี เทียบผลว่าจะผ่านเงื่อนไขการสร้างหรือไม่กับ `FrequencyReductionMethod.shouldGenerate` ของ Mojang

| วิธี | Frequency | Salt | Kabocha | Vantage |
|---|---:|---:|---:|---:|
| Default | 0.5 | 1234567 | 6,724/6,724 | 3,354/6,724 |
| Legacy Type 1 | 0.2 | 165745296 | 6,724/6,724 | 6,724/6,724 |
| Legacy Type 2 | 0.01 | 0 | 6,724/6,724 | 6,724/6,724 |
| Legacy Type 3 | 0.004 | 0 | 6,724/6,724 | 6,724/6,724 |

**ตัวอย่างที่ทดสอบซ้ำได้:** `Default`, Seed `4426`, Chunk `(-20, -20)`, Salt `1234567`, Frequency `0.5` ให้ผล `true` ใน Vanilla และ Kabocha แต่ได้ `false` ใน Vantage ตรวจลำดับอาร์กิวเมนต์ของ `get_large_feature_with_salt` ใน [Vantage](../../crates/pumpkin-world/src/generation/structure/placement.rs#L734) และ [Kabocha](https://github.com/ArkFlame/Kabocha/blob/2477ac30b097813fc9b96a9193a8f7015b1500d8/crates/pumpkin-world/src/generation/structure/placement.rs#L657) ประกอบกับการเปลี่ยนแปลงใน [298435c66](https://github.com/AtlasSolutionsMC/Vantage/commit/298435c66)

จาก Structure Set มาตรฐาน 21 ชุด มีเพียง Pillager Outpost, Buried Treasure และ Mineshaft ที่ใช้ Frequency ต่ำกว่า 1 โดยใช้ Legacy Type 1, 2 และ 3 ตามลำดับ ผลต่าง 3,370 กรณีจึงเกี่ยวข้องกับการตั้งค่าอย่างเช่น Data Pack ที่เลือก `Default` และลด Frequency ยังไม่พบผลโดยตรงจากจุดนี้ในชุดมาตรฐาน

## 4. คิวฟังก์ชันและเวลาโลก

เทียบ `TimerQueue` ของ Mojang กับ [คิวของ Vantage](../../crates/pumpkin-core/src/server/scheduler.rs) และ Kabocha โดยใช้ Callback จำลองบันทึกลำดับการเรียก ลูกศรแสดงการเปลี่ยน Tick ส่วนตัวอักษรติดกันหมายถึงทำงานใน Tick เดียวกัน

| กรณี | Vanilla | Kabocha | Vantage ฐาน | Vantage งานระหว่างพัฒนา |
|---|---|---|---|---|
| ใส่ A ซ้ำใน Tick เดียวกัน | A | AA | AA | A |
| ใส่ A B C D ตามลำดับใน Tick เดียวกัน | ABCD | ACBD | ACBD | ABCD |
| X ยกเลิก B ใน Tick เดียวกัน | X | XB | XB | X |
| ตั้ง A ไว้สอง Tick | A → A | A → A | A → A | A → A |
| ตั้ง A กับ B แล้วแทนที่ A ให้ไป Tick ถัดไป | B → A | B → A | B → A | B → A |
| ตั้ง A ที่ Tick 2, C ที่ 3, B ที่ 1 | B → A → C | B → A → C | B → A → C | B → A → C |
| **ตรงกับ Vanilla** | 6/6 | 3/6 | **3/6** | **6/6** |

ผล 6/6 ของงานระหว่างพัฒนาครอบคลุมการเรียกภายในคิวเดียว การเลือกระหว่างคิวกลางของ Vanilla กับคิวแยกตามโลกของ Paper มีผลกับการยกเลิกงานข้ามโลกและต้องทดสอบแยก รวมถึงการบันทึกคิวข้ามการเปิดเซิร์ฟเวอร์ใหม่

สำหรับเวลาโลก 49,000 Tick และ Timeline `day` ที่ยาว 24,000 Tick การอ่าน [คำสั่งเวลา](../../crates/pumpkin-core/src/command/commands/time.rs#L149) และ [สูตรคำนวณ](../../crates/pumpkin-core/src/world/environment/time.rs#L202) ให้ผลดังนี้:

| คำสั่ง | Vanilla 26.4.1 | Kabocha ฐาน | Vantage ฐาน |
|---|---:|---:|---:|
| `/time query day` | 1,000 | 2 | 2 |
| `/time query day repetition` | 2 | ไม่มีรูปแบบนี้ | ไม่มีรูปแบบนี้ |

คำสั่งแรกคืนตำแหน่งในรอบวันบน Vanilla ขณะที่โค้ด Rust ที่ตรวจคืนจำนวนรอบที่จบแล้ว ความต่างนี้มีผลกับ Command Block และ Data Pack ที่ใช้ค่าคืนไปคำนวณต่อ

## 5. ผลตรวจเกมเพลย์จากโค้ด

| ระบบ | สิ่งที่พบและขอบเขต |
|---|---|
| [Critical Hit](../../crates/pumpkin-core/src/entity/combat.rs#L38) | ทั้งสองโครงการตรวจความแรง `> 0.9` การตก พื้น และ Sprint แต่ใน `AttackType::new` ยังขาดการตรวจการปีน อยู่ในน้ำ ติด Blindness เป็นผู้โดยสาร และเป้าหมายเป็น `LivingEntity` ใน Vanilla ทดสอบแล้วว่าขณะตก การติด Blindness ทำให้โจมตีติดคริติคอลไม่ได้ |
| [Giant](../../crates/pumpkin-core/src/entity/mob/giant.rs#L61) | Vanilla มี Action Goal และ Target Goal อย่างละ 0 ทั้งสองโครงการลงทะเบียน 4 และ 1 ตามลำดับ รวมถึงว่ายน้ำ โจมตี เดินสุ่ม มองรอบตัว และเล็งผู้เล่น |
| [Cushion](../../crates/pumpkin-core/src/entity/decoration/cushion.rs) | ใน Vanilla ฟ้าผ่าทำลาย Cushion ที่ตั้ง `Invulnerable` ได้ เส้นทางความเสียหายที่ตรวจใน Rust ทั้งสองโครงการเช็กสถานะนี้ก่อน ควรทดสอบเหตุการณ์ฟ้าผ่าจริงบนทั้งสองเซิร์ฟเวอร์ |
| [Bad Omen](../../crates/pumpkin-core/src/entity/effect/bad_omen.rs#L20) | Vantage ตรวจ Spectator, Peaceful, การอยู่ในหมู่บ้าน และระดับ Raid สูงสุดก่อนให้ Raid Omen 600 Tick พร้อมเก็บตำแหน่งผู้เล่น ส่วน [Kabocha](https://github.com/ArkFlame/Kabocha/blob/2477ac30b097813fc9b96a9193a8f7015b1500d8/crates/pumpkin-core/src/entity/player.rs#L6835) ยังใช้ตำแหน่ง Raid ใกล้เคียงในระยะ 64 บล็อกเป็นทางเลือก และขาดเงื่อนไข Peaceful กับระดับ Raid ในจุดนี้ |
| [Redstone Torch](../../crates/pumpkin-core/src/block/blocks/redstone/redstone_torch.rs#L332) | เกณฑ์ Burnout คือ 8 ครั้งใน 60 Tick พัก 160 Tick และหน่วงการสลับ 2 Tick Vantage เก็บประวัติตามตำแหน่งเมื่อเปลี่ยน Torch ส่วน Kabocha ล้างประวัติ การแจ้งบล็อกข้างเคียงเพิ่มเมื่อ `LIT` เปลี่ยนอยู่ในงานระหว่างพัฒนา |
| [ของเหลว](../../crates/pumpkin-core/src/block/fluid/lava.rs#L248) | น้ำหน่วง 5 Tick ลาวา 30 หรือ 10 Tick ในมิติที่ลาวาไหลเร็ว เมื่อระดับลาวาสูงขึ้นและสถานะเดิมกับใหม่ไม่ใช่ลาวาที่กำลังตก Vantage มีโอกาส 3 ใน 4 ที่จะเพิ่มเวลาหน่วงเป็น 4 เท่าตาม Vanilla ส่วน Kabocha ใช้เวลาพื้นฐานในเส้นทางที่ตรวจ |
| [Tick Freeze](../../crates/pumpkin-core/src/command/commands/tick.rs#L198) | Vantage หยุดการเร่ง Tick และการเดินทีละ Tick ก่อน Freeze ส่วน Kabocha เรียก `set_frozen` โดยไม่มีขั้นตอนทั้งสองในจุดเดียวกัน |

การตรวจเบื้องต้นยังพบค่าพื้นฐานตรงกันในหลายจุด เช่น อายุไอเท็ม 6,000 Tick, TNT หน่วง 80 Tick และแรงระเบิด 4, Hopper หน่วง 8 Tick รวมถึงสูตรหน่วงของ Repeater ส่วนการตัดสินใจของ Breeze และ Warden, การเกิดม็อบ, โบนัส Mace, Ender Pearl, Knowledge Book, การสุ่มของ Farmland และการตกของบล็อกผ่านของเหลวยังต้องเทียบเหตุการณ์และผลข้างเคียงในโลกจริง

## 6. GameTest และการทดสอบซ้ำ

### Vanilla 26.4.1

ชุดอ้างอิงผ่าน **64/64 ครั้ง** จาก 8 กรณี กรณีละ 8 ครั้ง ได้แก่ Critical Hit กับ Blindness, Giant AI, Cushion โดนฟ้าผ่า, Observer ส่งพัลส์เข้า Comparator, Torch Burnout, Honey ดึง Entity, Slime ดัน Entity และ `minecraft:always_pass` ซึ่งเป็นกรณีควบคุม

### Vantage รอบแรก

| กลุ่ม | ผ่าน/ทั้งหมด |
|---|---:|
| Redstone Parity | 31/32 |
| Piglin และ Zoglin Parity | 2/2 |
| Hopper | 9/9 |
| Piston | 10/10 |
| Dispenser | 12/12 |
| Observer | 10/10 |
| Repeater | 6/6 |
| การนอน | 5/5 |
| น้ำ ลาวา และฟองน้ำ | 8/8 |
| Furnace และ Crafter | 6/6 |
| กลุ่มอื่น ๆ รวม Slime และ Honey | 35/37 |
| **รวม** | **134/137** |

### สามกรณีที่ไม่ผ่านรอบแรก

| กรณี | รอบแรก | ผลเมื่อตรวจซ้ำ |
|---|---|---|
| `redstone_parity_comparator_rejects_observer_pulse` | ที่ Tick 16 คาด `BlockStateId(34971)` แต่ได้ `34973` | แยกรันผ่าน 8/8 ครั้ง และผ่านอีกครั้งในโลกแยก ยังต้องหาสาเหตุที่ต่างเมื่อรันรวมกลุ่ม |
| `slime_pushed_up_launches_entities` | โหลดโครงสร้าง `DataVersion 5023` ไม่ได้ | ผ่านเมื่อใช้สำเนาที่แปลงด้วย DataFixer เป็น `5141` |
| `honey_pushed_sideways_drags_entities` | โหลดโครงสร้าง `DataVersion 5023` ไม่ได้ | ผ่านเมื่อใช้สำเนาที่แปลงด้วย DataFixer เป็น `5141` |

ผลรอบแรกยังคงเป็น 134/137 เพราะการรันซ้ำเปลี่ยนเงื่อนไขทดสอบ ส่วน Half Adder และ T Flip-Flop ผ่านแยกอย่างละ 8/8 ครั้ง โดย T Flip-Flop มีการเปลี่ยนวงจรทดสอบ จึงยังยืนยันผลของวงจรเดิมไม่ได้

### วงจรที่ใช้โครงสร้างเดียวกันทั้งสองเซิร์ฟเวอร์

ทดสอบเพิ่ม 9 วงจร วงจรละ 4 ครั้ง แยกจากสองชุดด้านบน Repeater ที่ตั้ง Delay 1 ถึง 4, Comparator พัลส์ยาว, ไดโอดกลับทิศ และ Piston กับ 13 บล็อกให้ผลตรงกัน อีกสองวงจรให้ผลต่าง:

| วงจร | Vanilla | Vantage | สิ่งที่ควรตรวจต่อ |
|---|---|---|---|
| `short_comparator` | ตรวจพบสัญญาณที่ Tick 3 ทั้ง 4 ครั้ง จึงผิดจากที่วงจรทดสอบคาด | ผ่านเงื่อนไขที่คาดว่าจะไม่มีสัญญาณ | บันทึกความยาวพัลส์จาก Test Block และลำดับการอัปเดต Comparator โดยใช้สัญญาณของ Vanilla เป็นเกณฑ์ |
| `push_12` | ผ่าน 4/4 ครั้ง | ไม่ถึงเงื่อนไขสำเร็จภายใน 40 Tick | ตรวจตำแหน่งบล็อกและเวลาที่สัญญาณไปถึงตัวรับก่อนสรุปสาเหตุ |

## 7. สถานะ Parity ที่ Kabocha บันทึกไว้

นับจาก [docs/PARITY.tsv ที่ 2477ac30b](https://github.com/ArkFlame/Kabocha/blob/2477ac30b097813fc9b96a9193a8f7015b1500d8/docs/PARITY.tsv) โดยแยกสถานะ `done` ออกจากหมายเหตุว่ายังไม่ได้ตรวจพฤติกรรมสำหรับโค้ดรุ่นนั้น สองคอลัมน์นี้นับรายการเดียวกันได้

| หมวด | รายการ | `done` | ระบุว่ายังไม่ได้ตรวจพฤติกรรม |
|---|---:|---:|---:|
| Entities | 160 | 159 | 50 |
| Blocks | 201 | 201 | 157 |
| Items | 54 | 54 | 43 |
| Commands | 92 | 92 | 75 |
| Redstone | 27 | 27 | 27 |
| Combat | 14 | 14 | 13 |
| World | 16 | 16 | 16 |
| **รวม** | **564** | **563** | **381** |

เมื่อตัด Commands ออก เหลือ 472 รายการ มีสถานะ `done` 471 รายการ มีหมายเหตุว่ายังไม่ได้ตรวจพฤติกรรม 306 รายการ และระบุว่าโค้ดเปลี่ยนหลังตรวจอีก 87 รายการ หมวด `own` แยกต่างหากมีสถานะ `partial` 658 จาก 1,098 รายการ จึงใช้จำนวน `done` ตัดสินความตรงกับ Vanilla ทั้งเกมไม่ได้

## 8. จุดที่ Paper และ Folia ใช้แนวทางต่างกัน

- **Paper 26.4.1:** [ค่าเริ่มต้นรายโลก](https://github.com/PaperMC/Paper/blob/f882058a08e49c0abfd9f1fd0ee14a55c6c08fd7/paper-server/src/main/java/io/papermc/paper/configuration/WorldConfiguration.java) ใช้ Redstone แบบ Vanilla, Hopper Transfer 8 Tick, เปิดการควบคุมจำนวนม็อบรายผู้เล่น และอนุญาต Critical Hit ส่วน [การทำซ้ำบล็อกด้วย Piston](https://github.com/PaperMC/Paper/blob/f882058a08e49c0abfd9f1fd0ee14a55c6c08fd7/paper-server/src/main/java/io/papermc/paper/configuration/GlobalConfiguration.java#L340) ปิดตามค่าเริ่มต้น และ [คำสั่ง `/schedule`](https://github.com/PaperMC/Paper/blob/f882058a08e49c0abfd9f1fd0ee14a55c6c08fd7/paper-server/patches/sources/net/minecraft/server/commands/ScheduleCommand.java.patch) ใช้คิวแยกตามโลก
- **Folia 26.3:** แบ่งการ Tick ตาม Region ปลั๊กอินต้องรองรับการทำงานลักษณะนี้ และ [Patch รุ่นที่ตรวจ](https://github.com/PaperMC/Folia/blob/78a3f6279967dbc6dc26f7683e29ab7c35106861/folia-server/minecraft-patches/features/0001-Region-Threading-Base.patch#L7385) ปิดการลงทะเบียน `/schedule` ข้อสังเกตนี้จำกัดอยู่ที่ Folia รุ่นดังกล่าว
- **Vantage:** ค่าเริ่มต้นของ [`region_tick_scheduler`](../../crates/pumpkin-config/src/world.rs#L104) คือ `false` เส้นทาง [Tick อิสระที่ตรวจ](../../crates/pumpkin-core/src/world/tick.rs#L558) กำหนดให้เปิดตัวเลือกนี้ ไม่มีปลั๊กอินโหลดอยู่ และไม่มีปลั๊กอินเฝ้าดู Entity Tick ยังต้องทดสอบการทำงานข้าม Region เมื่อเปิด PatchBukkit ก่อนประเมินความเข้ากันได้กับ Folia

## 9. ลำดับงานที่เสนอสำหรับ Vantage

1. **Combat และ Redstone:** ทดสอบ Critical Hit โดยสลับ Blindness น้ำ การปีน และการเป็นผู้โดยสารทีละข้อ เทียบลำดับ Scheduled Block Tick กับการแจ้งบล็อกข้างเคียงในสองวงจรที่ต่าง รวมถึงกรณีข้าม Chunk
2. **World Generation และการบันทึกสถานะ:** ใช้ตัวอย่าง Chunk `(-20, -20)` เป็นกรณีทดสอบก่อนแก้ลำดับอาร์กิวเมนต์ ตรวจทั้งสี่วิธีซ้ำ เทียบ Chunk Dump และทดสอบการบันทึก Random Sequence กับคิวฟังก์ชันข้ามการเริ่มระบบใหม่
3. **เกมเพลย์ที่ยังขาดหลักฐาน:** ตรวจ Inventory, Recipe Book, การตายและ Container แล้วเทียบ AI รายชนิดโดยเริ่มจาก Giant รวมถึงฟ้าผ่า ของเหลว และบล็อกที่เคลื่อนที่
4. **คำสั่งและปลั๊กอิน:** ตรวจ Clock กับ Timeline ของ 26.4.1 ให้ครบ ระบุขอบเขตคิว `/schedule` และทดสอบ Region Tick ทั้งเมื่อเปิดและปิด PatchBukkit
5. **การทดสอบประจำ:** ใช้ชุดอินพุตเดียวกันกับ Vanilla และ Vantage บันทึก Commit ของ Build, รุ่น Data Pack และผลรายกรณีทุกครั้ง แยกการตรวจข้อมูล การรันฟังก์ชัน และ [GameTest](../../INTEGRATION_TESTING.md) ออกจากกันเพื่อระบุได้ว่าความต่างเกิดที่ขั้นตอนไหน
