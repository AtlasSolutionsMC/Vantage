# ส่งต่องาน Vanilla parity ของ Vantage 26.4.1

ดู [ผลตรวจซ้ำหลังรวมสาขา](vanilla-parity-audit-26.4.1-th.md) สำหรับการแก้คิวข้ามมิติ การบันทึกสถานะ และคำสั่งเวลา

**จุดเริ่มสำหรับคนรับช่วง** ใช้ GitHub เป็นแหล่งหลัก เปิด [ชุดโค้ดที่ส่งขึ้น master](https://github.com/AtlasSolutionsMC/Vantage/compare/0653c99f9...ff350d016) แล้วอ่านผลตรวจในหัวข้อ 1 ก่อนตัดสินใจแก้ซ้ำ ชุดนี้ย้ายพฤติกรรมเกมตามข้อแตกต่างใน [รายงานต้นทาง](vanilla-parity-26.4.1-th.md) ข้อมูลสำหรับสร้างการทดลองใหม่อยู่ใน [ภาคผนวกพร้อมโค้ดทดสอบ](vanilla-parity-reproduction-26.4.1-th.md) ทั้งหมดใช้ได้จาก clone ใหม่

| จุดอ้างอิง | ค่าที่ใช้ |
|---|---|
| Repository | [AtlasSolutionsMC/Vantage](https://github.com/AtlasSolutionsMC/Vantage) สาขา `master` |
| ก่อนแก้ | `0653c99f94c06217544c9a567c5fa7fa98fa521e` |
| หลังแก้โค้ด 12 คอมมิต | `ff350d0162558f97ccae63e8e580cc815ac6fd32` |
| รายงานส่งต่อฉบับแรก | `6c1ab64f5fc011a3f8f8592ebeefab59918d5f68` เพิ่มเอกสารอย่างเดียว |
| ตัวอ้างอิง | Minecraft Java Edition 26.4.1, DataVersion 5141, Data Pack 129.0 |
| Kabocha ที่ใช้เปรียบเทียบ | [2477ac30b](https://github.com/ArkFlame/Kabocha/tree/2477ac30b097813fc9b96a9193a8f7015b1500d8) ใช้เฉพาะพฤติกรรมที่ตรวจว่าตรงกับ Java |
| ขอบเขตการส่ง | เฉพาะไฟล์ในช่วงคอมมิตข้างต้น งานที่ยังไม่ commit ในโฟลเดอร์พัฒนาเดิมของผู้ใช้ไม่ได้รวมมา โดยเฉพาะงาน PatchBukkit และงานคำสั่งอื่น |

## 1. สิ่งที่ยืนยันได้ ณ จุดส่งต่อ

ตรวจจาก `6c1ab64f5` ซึ่งมีโค้ดเดียวกับ `ff350d016` หลังแก้ปัญหา E0716 และ import แล้ว โดยไม่ได้เพิ่มการแก้โค้ดเกมในรอบเขียนรายงาน

- **pumpkin-core ผ่าน 8/8** ทดสอบ Critical Hit, Giant, Cushion, การโหลดคิว, การโหลด random sequence, ผลคืน timeline, การปฏิเสธคำสั่งเวลาและอากาศระหว่าง unload และการแยก feedback ออกจากผลของ command block มีอีก 1,897 เทสต์ที่ไม่ได้เลือกในรอบนี้
- **pumpkin-world** ผ่าน 1/1 สำหรับการเรียง salt และพิกัดใน default frequency มีอีก 562 เทสต์ที่ไม่ได้เลือกในรอบนี้
- **ภาคผนวก** ดึงโค้ดจาก Markdown ไปสร้างในโฟลเดอร์ว่างแล้ว โปรแกรม Java 3 ตัวคอมไพล์และทำงานได้ ไฟล์ TSV ความถี่และคิวตรงกับชุดเดิมทุกไบต์ Java อ่านเซฟตัวอย่างกลับได้ ไฟล์ NBT วงจรทั้ง 6 ตัวตรงกับต้นฉบับ และ Java ให้ผลตามคาด 24/24 ครั้ง ประกอบด้วย ACCEPT 20 ครั้ง และ FAIL ที่ตั้งใจใช้ตรวจสัญญาณ 4 ครั้ง ณ tick 3
- **ยังไม่ยืนยัน** การ build binary `pumpkin` ฉบับสุดท้ายและการรันเซิร์ฟเวอร์ Vantage จาก binary นี้, GameTest หลังแก้, ชุดทดสอบทั้งหมด, Clippy และการปิดเปิด process ข้ามระบบ ขั้นตอนสำหรับตรวจรอบถัดไปอยู่ด้านล่าง

| เรื่อง | ผลที่มีหลักฐาน | ขอบเขตที่ยังเปิดอยู่ |
|---|---|---|
| ความถี่โครงสร้าง | เทียบผลฟังก์ชันก่อนและหลังกับ Java รายพิกัด จากผิด 3,370 จุดเหลือ 0 จาก 26,896 จุด | การสร้าง chunk เต็มและความต่างข้ามรอยต่อโลกเดิม |
| Critical Hit, Giant, Cushion | ย้ายเทสต์ลงรุ่นก่อนแก้แล้วล้มเหลวทั้ง 3 ตามที่คาด ดูผลหลังแก้ด้านบน | การเล่นด้วย client จริง การเดินทางของสายฟ้าและเหตุการณ์ปลั๊กอิน |
| คิวและการสุ่ม | มีตัวอย่าง NBT จาก Java, ลำดับคิว 6 แบบ และตัวเลขอ้างอิง | ปิดและเปิด process ใหม่ทั้งฝั่ง Vantage และอ่านกลับด้วย Java |
| เวลา | มีเทสต์ผ่าน dispatcher สำหรับ 4 timeline และคำสั่งที่ต้องปฏิเสธ | clock ที่ไม่มีมิติใช้งาน ความคงอยู่ของ rate/pause และการส่ง packet |
| Redstone | ทำซ้ำความต่างของ START บนรุ่นก่อนแก้ได้ แยกสัญญาณตรงกับหน่วงเวลาได้ | ต้องเทียบ XML หลังแก้ทั้งเดี่ยว กลุ่ม และข้าม chunk |
| Honey และ Slime | ใช้ Mojang DataFixer แปลง 5023 → 5141 ยืนยันว่าเนื้อหาอื่นเท่าเดิม | ตรวจ GameTest จากไฟล์ที่ commit จริงทุก rotation |

**วิธีอ่านสถานะ** การผ่านเทสต์หน่วยครอบคลุมเฉพาะเงื่อนไขที่เทสต์สร้างขึ้น การเทียบตัวเลขแยกฟังก์ชันยังไม่ครอบคลุมการ tick ของโลก และผล GameTest ในรายงานต้นทางเป็นของรุ่นก่อนแก้ ห้ามนำยอดผ่านรอบเดิมไปรวมเป็นผลของ `ff350d016`

## 2. เริ่มใหม่จากเครื่องอื่น

### 2.1 เลือก revision ให้ชัดเจน

หากต้องการทำงานต่อจาก master ล่าสุด ให้บันทึก SHA ปัจจุบันและดูว่าไฟล์ที่เกี่ยวข้องเปลี่ยนไปหลังส่งงานหรือยัง ถ้าต้องการทำซ้ำผลเดิม ให้ใช้ worktree แยกที่ `ff350d016` โดยเปิดเอกสารนี้จาก clone หลักไว้ด้วย เพราะเอกสารถูกเพิ่มภายหลัง

```powershell
git clone https://github.com/AtlasSolutionsMC/Vantage.git
Set-Location Vantage
git fetch --no-tags origin master
git rev-parse origin/master
git log --oneline 0653c99f9..ff350d016
git diff --stat ff350d016..origin/master -- crates assets/tests
git worktree add --detach ../vantage-2641-check ff350d016
```

ทำงานจริงใน clone หลักด้วย branch ใหม่จาก `origin/master` เช่น `git switch -c parity/followup-2641 origin/master` ใช้ worktree ที่แยกไว้เมื่อต้องการผลอ้างอิงเท่านั้น หากเริ่มจาก clone เก่าให้ตรวจ `git status --short` ก่อนเสมอ ไฟล์ที่แตะทับกันได้แก่ `time.rs`, `schedule.rs`, `server/mod.rs`, `world/mod.rs` และ `redstone_torch.rs` อย่าใช้การล้าง working tree เพื่อแก้ความต่าง

อ่าน [AGENTS.md](../../AGENTS.md), [กติกาการแก้ไข](../../.agents/skills/pumpkin-contributing/SKILL.md), [คู่มือโลก](../../crates/pumpkin-world/AGENTS.md) และ [คู่มือ GameTest](../../INTEGRATION_TESTING.md) ดู [Cargo.toml](../../Cargo.toml) และ [rust-toolchain.toml](../../rust-toolchain.toml) ตาม revision ที่เลือก โค้ดชุดนี้ใช้ Rust edition 2024 และประกาศขั้นต่ำ 1.97 สภาพแวดล้อมเดิมใช้ Windows x64, GNU toolchain, Rust stable 1.101.0, JDK 25, CMake และ Ninja ใช้ Python 3 หรือ Node.js เฉพาะงานประกอบการเทียบที่ต้องใช้

### 2.2 เตรียม build และเก็บผล

ตัวอย่างด้านล่างใช้ PowerShell 7 จากราก checkout ที่ต้องการทดสอบ ใช้โฟลเดอร์ target เฉพาะ checkout นี้ เพื่อให้ build script ตรวจ datapack สำหรับโฟลเดอร์นี้โดยตรง หากใช้ target อื่น ให้เปลี่ยนพาธ binary ในภาคผนวกตามด้วย

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) "target"
$env:CARGO_BUILD_JOBS = "2"
$env:CARGO_PROFILE_DEV_DEBUG = "0"
$env:CARGO_PROFILE_TEST_DEBUG = "0"
$env:RUST_MIN_STACK = "16777216"
$env:RUST_TEST_THREADS = "2"
rustc -Vv
cargo -V
git rev-parse HEAD
cargo build --locked -p pumpkin
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
Test-Path assets/datapack/data/minecraft/timeline/day.json
Test-Path assets/datapack/data/minecraft/test_instance/always_pass.json
cargo test --locked -p pumpkin-world --lib default_frequency_uses_
cargo test --locked -p pumpkin-core --lib -- falling_attacks_check summoned_giant_has_no lightning_breaks_an_invulnerable saved_sequences_resume reloading_keeps_fifo timeline_queries_return time_and_weather_commands command_block_feedback_and_result
```

[build.rs](../../crates/pumpkin-data/build.rs) ดาวน์โหลดและแตก datapack เมื่อขาดไฟล์ได้ หากมีเซิร์ฟเวอร์ JAR ของ Mojang อยู่แล้วให้ตั้ง `$env:PUMPKIN_MINECRAFT_SERVER_JAR` เป็นพาธเต็มของไฟล์ bundler ก่อน build ตัวเลือก `--offline` ของ Cargo ต้องมี dependency ใน cache ครบ และไม่ได้จัดหา JAR ให้เอง ไม่ต้องคัดลอก target หรือ cache จากเครื่องเดิม

| อาการที่พบ | วิธีแยกสาเหตุ |
|---|---|
| `pumpkin-data` แจ้งอ่าน JSON ไม่ได้หลายไฟล์ | รอบแรกขาด 39 รายการจาก `assets/datapack` ใน worktree ใหม่ ตรวจสองพาธด้านบน ใช้ target ใหม่และให้ build script แตกไฟล์ทั้งหมดก่อน หลีกเลี่ยงการแก้ generated Rust ทีละบรรทัด |
| `E0716` ใน `time.rs` ที่การสร้างข้อผิดพลาด | เคยพบกับโค้ดระหว่างแก้ 3 จุด ตรวจ SHA และรูปแบบ `const { CommandErrorType... }` ในโค้ดที่ส่งจริงก่อนวิเคราะห์ log เก่า |
| `Blocking waiting for file lock` | Cargo อีกคำสั่งกำลังใช้ target เดียวกัน ให้แยกลำดับการ build และ test ออกจากกัน |
| `Unsupported structure DataVersion 5023` | ตรวจว่าไฟล์ Honey และ Slime มาจาก `8bade41ee` และไม่ได้ส่ง `--packs` ไปยังสำเนาเก่า |
| รายงานว่า 0 tests | ตัวกรองไม่ตรงหรือเลือก crate ผิด ใช้ `cargo test --locked -p pumpkin-core --lib -- --list` และตรวจชื่อเทสต์ |

เมื่อเทสต์เฉพาะจุดผ่านแล้ว ค่อยรันชุดกว้าง เก็บ stdout, stderr, exit code และจำนวน test ของแต่ละคำสั่งแยกกัน ถ้า master ขยับให้รันซ้ำบน SHA ที่จะส่งจริง

```powershell
git diff --check 0653c99f9..ff350d016
cargo fmt --all -- --check
cargo test --locked -p pumpkin-core -p pumpkin-world -p pumpkin-command -p pumpkin-util --lib
cargo clippy --locked -p pumpkin-core -p pumpkin-world -p pumpkin-command -p pumpkin-util --all-targets
```

## 3. สิ่งที่เปลี่ยนในแต่ละระบบ

### 3.1 การสร้างโครงสร้างในโลก

คอมมิต `c05d92a75` แก้ [placement.rs](../../crates/pumpkin-world/src/generation/structure/placement.rs) ลำดับเรียกคือ `apply_frequency_reduction` → `should_generate_frequency` → `get_large_feature_with_salt` กรณี default ส่ง `(seed, salt as i32, chunk_x, chunk_z)` ตาม Java ส่วน legacy ทั้งสามใช้สูตรคนละแบบ อย่าสลับพารามิเตอร์ใน helper กลาง เพราะมีผู้เรียกอื่นที่ต้องใช้ลำดับเดิม

| วิธี | salt | frequency | ก่อนแก้ตรงกับ Java | หลังแก้ตรงกับ Java |
|---|---:|---:|---:|---:|
| default | 1234567 | 0.5 | 3,354/6,724 | 6,724/6,724 |
| legacy_type_1 | 165745296 | 0.2 | 6,724/6,724 | 6,724/6,724 |
| legacy_type_2 | 0 | 0.01 | 6,724/6,724 | 6,724/6,724 |
| legacy_type_3 | 0 | 0.004 | 6,724/6,724 | 6,724/6,724 |

เทสต์ถาวร `default_frequency_uses_the_placement_salt_before_the_chunk_coordinates` ใช้ seed 4426 ที่ `(-20,-20)` ต้องได้ true และ `(-19,-18)` ต้องได้ false สองจุดนี้เคยกลับด้านทั้งคู่ ผลเต็มมาจากการเรียกฟังก์ชัน Rust แยกกับ Java ดูวิธีสร้างไฟล์ TSV และค่าตรวจสอบในภาคผนวก

งานต่อไปให้เทียบ chunk ที่สร้างใหม่จาก seed และ datapack ตรงกัน ตรวจ structure starts และ references แยกจาก terrain อย่าใช้ผล true ของตัวลดความถี่เป็นข้อสรุปว่าต้องมีอาคารจริง เพราะยังมีการกรอง biome, spacing และเงื่อนไขระยะห่าง ไม่ต้องลบ chunk ของโลกเดิมเพื่อทดสอบ

### 3.2 Combat และอาวุธ

คอมมิต `b73ddb029` และ `3a393bce2` เปลี่ยน [AttackType และ Mace](../../crates/pumpkin-core/src/entity/combat.rs), [การโจมตีและคูลดาวน์ของผู้เล่น](../../crates/pumpkin-core/src/entity/player.rs) และ [Spear](../../crates/pumpkin-core/src/item/items/spear.rs) ให้ตรวจเป้าหมายจริง ใช้ attack speed และ attack damage หลังรวม modifier แล้ว และลดการนำผล Strength หรือ Weakness มาคำนวณซ้ำ

`AttackType::new` ตรวจความแรงมากกว่า 0.9 ก่อน ผู้เล่น sprinting เข้าเส้นทาง knockback การติดคริติคอลต้องมีระยะตกมากกว่า 0 ไม่แตะพื้น ไม่ปีน ไม่อยู่ในน้ำ ไม่ติด Blindness ไม่โดยสาร และเป้าหมายต้องเป็น LivingEntity ส่วน `can_smash_attack` ของ Mace ตรวจระยะตกมากกว่า 1.5 และไม่ได้ร่อนด้วยปีก

เทสต์ `falling_attacks_check_the_attacker_and_the_actual_target` ใช้ผู้เล่น Java จำลอง ตก 2 บล็อก มือเปล่า เป้าหมายเป็นวัวตัวใหม่ทุกครั้ง ตัวเลขด้านล่างเป็นพลังชีวิตที่ลดลง

| เงื่อนไข | ผลที่คาด |
|---|---|
| 5 tick หลังตี ไม่มีข้อห้าม | 1.5 |
| 4 tick หลังตี | 0.848 โดยยอมให้คลาดเคลื่อนน้อยกว่า 0.000001 |
| สลับ Blindness, น้ำ, บันได, โดยสารรถราง ทีละอย่าง | 1.0 แต่ละกรณี |
| เอาบันไดออก | กลับเป็น 1.5 |
| Strength I เมื่อชาร์จเต็ม | 6.0 |
| เล็งรถรางโดยตรง | ประเภท Strong |

ตรวจเพิ่มที่ระยะตก 1.5 และมากกว่า 1.5 เล็กน้อย เปรียบเทียบขณะร่อนและไม่ร่อน ตรวจความทนทานของอาวุธ เสียง เอฟเฟกต์ และการเปลี่ยนอาวุธขณะติดสถานะ เทสต์มือเปล่าด้านบนยังไม่ได้พิสูจน์ค่าโบนัส Mace ทุกช่วงหรือการตีด้วย Spear

### 3.3 Giant, Cushion และความคุ้มกันชั่วคราว

- `b82fdda78` ปรับ [Giant](../../crates/pumpkin-core/src/entity/mob/giant.rs) ให้ใช้ attribute จากข้อมูลเกมและไม่มีทั้ง action goal และ target goal เทสต์ `summoned_giant_has_no_action_or_target_goals` ตรวจเส้นทางสร้าง entity จริง การไม่มี goal ไม่ได้ปิดแรงโน้มถ่วงหรือการชน
- `97e19ac78` และ `06d73d71c` แก้ [Cushion](../../crates/pumpkin-core/src/entity/decoration/cushion.rs), [Lightning](../../crates/pumpkin-core/src/entity/lightning.rs), [Entity](../../crates/pumpkin-core/src/entity/mod.rs) และ [LivingEntity](../../crates/pumpkin-core/src/entity/living.rs) แยก `invulnerable_time` ออกจาก cooldown เมื่อถูกโจมตี เก็บสีของเบาะ แยกผู้ได้รับเครดิต Channeling ออกจากผู้ก่อดาเมจ และตั้งสถานะไอเท็มก่อนส่งเข้ากระบวนการ spawn
- จุดที่ใช้กลไกร่วมและควรตรวจย้อนหลัง ได้แก่ skeleton trap, การแปลงร่างม็อบ, Nether Star จาก Wither, Ghast, Warden, Sulfur Cube และ Evoker Fangs ดูรายชื่อไฟล์ด้วย `git diff --name-only 0653c99f9..ff350d016 -- crates/pumpkin-core/src/entity`

เทสต์ `lightning_breaks_an_invulnerable_cushion_and_protects_its_drop` ตั้งเบาะสีแดงเป็น Invulnerable ตรวจว่าการเรียก damage ทั่วไปยังถูกปฏิเสธ จากนั้นเรียกเหตุการณ์ฟ้าผ่าซ้ำสองครั้งโดยมีผู้เล่น Creative เป็นผู้ทำให้เกิดสายฟ้า ต้องเหลือไอเท็มสีแดงชิ้นเดียว มี `invulnerable_time=20` เมื่อครบ 19 tick ยังอยู่รอด เมื่อครบ 20 tick ฟ้าผ่าซ้ำจึงทำลายได้ ควรยืนยันซ้ำโดยเรียกสายฟ้าจริงผ่านโลก ตรวจกรณีปิด entity drops และปลั๊กอินยกเลิกการเกิดไอเท็มด้วย

### 3.4 คิว `/schedule` และการอ่านโลกเดิม

คอมมิต `5aad1ff56` ใช้คิวกลางหนึ่งคิวต่อเซิร์ฟเวอร์ตาม Vanilla ไม่ได้นำพฤติกรรมแยกคิวรายโลกของ Paper มาใช้

| ขั้นตอน | ไฟล์และจุดตรวจ |
|---|---|
| รับคำสั่ง | [schedule.rs](../../crates/pumpkin-core/src/command/commands/schedule.rs) ตรวจ function หรือ tag ผ่าน [DatapackManager](../../crates/pumpkin-core/src/data/datapack/mod.rs) ปฏิเสธเวลา 0, ฟังก์ชันที่ไม่รู้จัก และ macro ที่เรียกตรง |
| คำนวณเวลา | ใช้ `world_age` ของโลกต้นทางบวกเวลาหน่วง ไม่ผูกกับเวลาที่ process เปิดอยู่ ผลคืนเป็นเวลาเป้าหมาย modulo 2,147,483,647 |
| เก็บงาน | [scheduler.rs](../../crates/pumpkin-core/src/server/scheduler.rs) ใช้ `BTreeMap<i64, VecDeque<...>>` เรียง tick แล้วเรียงลำดับเพิ่มงานใน tick นั้น |
| เรียกงาน | [World::advance_environment](../../crates/pumpkin-core/src/world/mod.rs) เรียกใน Overworld หลักหลังเพิ่มอายุโลก `pop_due` หยิบทีละงานและปล่อยล็อกก่อน execute เพื่อให้ callback ยกเลิกงานอื่นได้ |
| บันทึก | [Server::new และ save_world_info](../../crates/pumpkin-core/src/server/mod.rs) โหลดและบันทึกผ่าน [data_files.rs](../../crates/pumpkin-world/src/world_info/data_files.rs) |

**สิ่งที่ต้องรักษา** `append` ที่ ID และ tick ซ้ำต้องเหลืองานเดียว ID เดียวคนละ tick อยู่ร่วมกันได้ `replace` ลบ ID เดิมทุกเวลาก่อนเพิ่มใหม่ `clear` ต้องคืนจำนวนที่ลบได้ หาก X เรียก `clear B` ขณะ X และ B ถึงกำหนดใน tick เดียวกัน B ต้องไม่ทำงาน ห้ามย้ายทั้งชุดออกจากคิวก่อนเรียก X

เทสต์ `reloading_keeps_fifo_order_and_cancellation_between_callbacks` สร้าง tag และ function ที่ tick 12 มี ID ซ้ำและงานอีกตัวที่ tick 18 จากนั้นบันทึก โหลด และลบระหว่างเรียก ตรวจลำดับคิวภายใน นำผล Java ทั้ง 6 แบบจากภาคผนวกมาเทียบเพิ่มเมื่อตรวจผ่านคำสั่งจริง

**ตัวอย่างทดสอบด้วย scoreboard ในโลกทดลอง** สร้าง datapack ใต้ `<world>/datapacks/parity/` ให้มี `pack.mcmeta` และไฟล์ข้อความใน `data/demo/function/` ตามตาราง ใช้ชื่อไฟล์ตัวพิมพ์เล็ก บันทึก UTF-8 ไม่มี BOM คำสั่งในไฟล์ไม่ใส่เครื่องหมาย / และแยกบรรทัดตามลำดับ

```json
{"pack":{"description":"Vantage schedule parity","min_format":[129,0],"max_format":[129,0]}}
```

| ไฟล์ | บรรทัด 1 | บรรทัด 2 |
|---|---|---|
| `a.mcfunction` | `scoreboard players operation trace parity *= ten parity` | `scoreboard players add trace parity 1` |
| `b.mcfunction` | `scoreboard players operation trace parity *= ten parity` | `scoreboard players add trace parity 2` |
| `x.mcfunction` | `scoreboard players add trace parity 9` | `schedule clear demo:b` |

เปิดเซิร์ฟเวอร์ ตรวจว่า pack เปิดใช้งานด้วย `datapack list enabled` แล้วสร้าง objective ในโลกใหม่เพียงครั้งเดียว คำสั่งต่อไปนี้ใช้คอนโซลเซิร์ฟเวอร์ ถ้ารันในแชตให้เติม / หน้าแต่ละคำสั่ง

```text
scoreboard objectives add parity dummy
scoreboard players set ten parity 10
scoreboard players set trace parity 0
tick freeze
schedule function demo:a 5t append
schedule function demo:a 5t append
schedule function demo:b 5t append
tick step 5
```

รอให้ครบ 5 tick แล้วสั่ง `scoreboard players get trace parity` คาด 12 ค่าที่เป็น 112 แสดงว่างานซ้ำหลุดมา ส่วน 21 แสดงว่าลำดับสลับ เมื่อเกมกลับสู่สถานะ freeze ให้รันชุดถัดไป

```text
scoreboard players set trace parity 0
schedule function demo:x 5t append
schedule function demo:b 5t append
tick step 5
```

รอให้ครบแล้วอ่าน trace อีกครั้ง คาด 9 หากได้ 92 ให้ตรวจการดึงงานที่ครบกำหนดทั้งชุดก่อน callback ทดสอบ `replace` โดยตั้ง A ที่ 5t, B ที่ 5t และ A ที่ 10t แบบ replace เริ่ม trace ที่ 0 หลัง 5 tick ต้องได้ 2 และหลังอีก 5 tick ต้องได้ 21 เสร็จแล้วใช้ `tick unfreeze`

**ข้ามการเปิดใหม่** ตั้ง trace เป็น 0 จากนั้นตั้ง A และ B ที่เวลาเดียวกันขณะ freeze โดยเผื่อเวลา 1,200 tick ใช้ `save-all` รอข้อความยืนยันว่าบันทึกเสร็จแล้วจึง `stop` จด `time query gametime` ก่อนปิด ตรวจ `trigger_time` ในไฟล์เซฟ เปิดใหม่ด้วยโลกเดิมและ pack เดิม รอจนถึงอายุโลกเป้าหมาย ต้องได้ 12 เพียงครั้งเดียว เปิดซ้ำอีกครั้งต้องไม่เรียกงานเก่า ทดสอบ tag และการสั่งจาก Nether เพิ่ม โดยตรวจว่า ID ตรงกันยังใช้คิวเดียวกัน หากโลกปลั๊กอินมีอายุไม่เท่ากับโลกหลักให้บันทึกทั้งสองค่า

### 3.5 Random Sequence และรูปแบบข้อมูล

คอมมิต `9ae785892` ใช้ [RandomSequences::load และ to_nbt](../../crates/pumpkin-core/src/world/random_sequences.rs) ร่วมกับ [Xoroshiro::new และ state](../../crates/pumpkin-util/src/random/xoroshiro128.rs) รักษาสถานะสองคำ 64 บิตตามลำดับ lo, hi มีการแปลงชนิด signed ของ NBT กับ unsigned ของ Rust โดยคงรูปแบบบิต อย่านำสถานะที่โหลดไปผสม seed ซ้ำ

คำสั่ง `save-all` ทำงานแบบ asynchronous ให้รอผลสำเร็จก่อนสั่ง `stop` ใช้โลกทดลอง seed **4426** ใน Overworld เริ่มด้วยการ reset เฉพาะชื่อที่ทดสอบ การใช้ `reset *` จะล้างลำดับอื่นทั้งเซิร์ฟเวอร์

```text
random reset minecraft:check -7 true true
random value 1..1000000 minecraft:check
random value 1..1000000 minecraft:check
random value 1..1000000 minecraft:check
save-all
stop
```

| จุดตรวจ | ค่าอ้างอิง Java |
|---|---|
| สามครั้งแรก | 117477 → 528501 → 428499 |
| `data.sequences["minecraft:check"].source` หลังครั้งที่ 3 | `[L;-4927312247205040355L,-7706237912306655143L]` |
| เปิดใหม่แล้วใช้คำสั่ง value เดิมอีก 4 ครั้งโดยไม่ reset | 620454 → 275577 → 928820 → 691425 |

การ reset เฉพาะชื่อไม่เปลี่ยน salt เริ่มต้นของลำดับอื่น โปรแกรม DataProbe ในภาคผนวกใช้ `setSeedDefaults(-7,true,true)` จึงได้ค่าเริ่มต้นของไฟล์เป็น −7 ด้วย หากเปรียบเทียบทั้งไฟล์ให้สร้างในโลกทดลองว่างด้วย `random reset * -7 true true` แล้วสุ่มสามครั้ง เทสต์ `saved_sequences_resume_the_vanilla_stream_and_keep_reset_defaults` ตรวจกรณีเปลี่ยนค่าตั้งต้นเป็น 99, false, false หลังสุ่มไปแล้ว ลำดับเดิมต้องเดินต่อได้ และใช้ค่าใหม่เมื่อถูก reset

**พาธและข้อควรระวังก่อนย้ายเซฟ**

| ข้อมูล | ตำแหน่งและรูปแบบ |
|---|---|
| คิว | `<world>/data/minecraft/scheduled_events.dat` → `data.events[]` มี `id`, `trigger_time` แบบ long, `callback.type` เป็น `minecraft:function` หรือ `minecraft:function_tag` และ `callback.id` แบบไม่มี # ส่วน ID ของงาน tag ในคิวมี # |
| การสุ่ม | `<world>/data/minecraft/random_sequences.dat` → `data.salt`, `data.include_world_seed`, `data.include_sequence_id`, `data.sequences` ฟิลด์ boolean ที่ละไว้มีค่าเริ่มต้น true |
| ตำแหน่งสำรอง | ถ้าไม่มีไฟล์หลัก จะค้น `<world>/dimensions/minecraft/overworld/data/minecraft/` แยกตามชื่อไฟล์ เมื่อบันทึกใหม่เขียนที่ตำแหน่งหลัก หากมีสองสำเนาให้ถือไฟล์หลักเป็นตัวกำหนด |

ก่อนทดสอบเซฟที่ใช้อยู่ ให้ปิดเซิร์ฟเวอร์และสำรองทั้งโฟลเดอร์โลก รวม `level.dat`, datapack และไฟล์ทุกมิติ ใช้สำเนาแยกสำหรับแต่ละ revision คิวผูกกับอายุโลก การย้อนเฉพาะไฟล์คิวโดยไม่ย้อนเวลาโลกอาจทำให้งานถึงกำหนดทันที หากพบ `Invalid scheduled_events.dat` หรือ `Invalid random_sequences.dat` ให้เก็บไฟล์ต้นฉบับ ตรวจรูปแบบ NBT และชนิด callback ที่ไม่รองรับก่อนเปิดซ้ำ หลีกเลี่ยงการล้างไฟล์เพื่อให้เซิร์ฟเวอร์เปิดได้

### 3.6 เวลา นาฬิกา และ Timeline

คอมมิต `ff350d016` เปลี่ยน [time.rs](../../crates/pumpkin-core/src/command/commands/time.rs) และกรณีทดสอบใน [command block](../../crates/pumpkin-core/src/block/blocks/command.rs) ใช้ `resolve_clock` หา default_clock ของ dimension type จาก registry คำสั่ง `time of` เลือกโลกที่โหลดอยู่ตาม clock และตรวจว่า timeline ใช้นาฬิกาเดียวกัน

**การเปลี่ยนที่กระทบ datapack** สคริปต์ที่เคยอ่านจำนวนวันด้วย `time query day` ต้องย้ายไป `time query day repetition` ส่วนสคริปต์เก่าที่ใช้ `time query daytime` ให้เปลี่ยนเป็น `time query day` เมื่อใช้ชุด 26.4.1 นี้ ตรวจการใช้งานใน command block และไฟล์ mcfunction ด้วย

ทดสอบใน Overworld โดย freeze เกมก่อน `time set 49000` เพื่อกันเวลาขยับระหว่างคำสั่ง ใช้ `execute store result score trace parity run time query day` แล้วอ่านคะแนนเพื่อตรวจค่าที่โปรแกรมนำไปคำนวณต่อ

| คำสั่ง | ผลที่คาด |
|---|---|
| `time query time` | 49000 |
| `time query day` | 1000 |
| `time query day repetition` | 2 |
| `time of minecraft:overworld query minecraft:day` | 1000 |
| `time query moon` | 49000 จากคาบ 192000 |
| `time query villager_schedule repetition` | 2 |
| `time query early_game repetition` | 0 เพราะไม่มีคาบ |
| `time query gametime` | อายุโลกที่ไม่ถูกแก้ด้วย time set |
| `time query missing` หรือ `time of missing set 1` | รายงานข้อผิดพลาด ค่าเดิมต้องไม่เปลี่ยน |

เทสต์ `timeline_queries_return_ticks_or_completed_periods` ครอบคลุมคำสั่งหลักและชื่อที่ไม่ถูกต้อง หากพบว่า query ผิด ให้ตรวจ NBT ของ registry, ค่า `clock` และ `period_ticks` ก่อนแก้ [LevelTime](../../crates/pumpkin-core/src/world/environment/time.rs) เพราะผู้เรียก `query_day()` ภายในอื่นยังต้องใช้จำนวนวันที่จบไปแล้ว

**ส่วนที่ยังต่างหรือควรตรวจเพิ่ม**

1. `time set day/noon/night/midnight` ยังใช้ preset คงที่ Vanilla เลื่อนไปยัง marker ครั้งถัดไปตาม timeline ตัวอย่างที่ 49000 เมื่อสั่ง noon ควรไป 54000 และสั่ง day ที่ 49000 ควรแจ้งว่าอยู่ตรง marker อยู่แล้ว
2. ตรวจคำสั่งตั้งเวลาเดิม pause ซ้ำ resume ซ้ำ และ rate เดิม ซึ่ง Java ส่งข้อผิดพลาด รวมถึง marker เพิ่มจาก datapack และคำแนะนำอัตโนมัติ
3. Nether ไม่มี default clock แต่ควรใช้ `time of minecraft:overworld ...` ได้ End ใช้ `minecraft:the_end` การหา clock ผ่านโลกที่โหลดอยู่ยังไม่ครอบคลุม clock ที่ไม่มีโลกใช้งานหรือมีหลายโลกอ้างชื่อเดียวกัน
4. [การเก็บ world_clocks.dat](../../crates/pumpkin-world/src/world_info/data_files.rs) ยังเน้น total_ticks ตรวจ partial_tick, rate, paused หลังเปิดใหม่ และการส่ง ID นาฬิกาให้ client ใน [Player::send_time](../../crates/pumpkin-core/src/entity/player.rs) อย่าเปลี่ยน packet ซิงก์อายุโลกเป็นการส่งสถานะนาฬิกาครบชุดทุก 20 tick โดยไม่ตรวจการเคลื่อนที่ของ piston ซ้ำ

### 3.7 Redstone และ GameTest

`8bade41ee` เปลี่ยน [TestBlockBlockEntity::trigger](../../crates/pumpkin-core/src/block/entities/test_block.rs) ให้ START เปิดสัญญาณและแจ้งเพื่อนบ้านโดยไม่ตั้งงาน reset เองหลัง 1 tick ใน Java 26.4.1 คำสั่ง `willTickThisTick` เป็นการถามว่ามีงานรออยู่ เมื่ออ่าน bytecode จะเห็นว่าค่าที่ได้ถูกทิ้ง ไม่มีการเพิ่มงานใหม่ เส้นทาง reset ที่ถูกสั่งจริงยังอยู่ใน [TestBlock](../../crates/pumpkin-core/src/block/blocks/test_block.rs)

จุดนี้อธิบายว่าทำไมสัญญาณจาก START ตรงไปยัง comparator หรือ piston จึงหายไปก่อนที่ตัวรับจะเห็นในรุ่นเดิม ชื่อ `short_comparator` สืบมาจากชื่อเคสเดิม ห้ามใช้ผลนี้เหมารวมว่าพัลส์หนึ่ง tick จาก observer จริงต้องผ่าน comparator เหมือนกัน การทดสอบสัญญาณชั่วคราวจริงต้องใช้แหล่งกำเนิดที่มีขอบสัญญาณตกแน่นอน

`a2a425458` เปลี่ยน [RedstoneTorchBlock](../../crates/pumpkin-core/src/block/blocks/redstone/redstone_torch.rs) จาก `placed` เป็น `on_state_placed` เพื่อแจ้งเพื่อนบ้านเมื่อเปลี่ยน LIT ในบล็อกชนิดเดิมด้วย ตรวจไฟผ่านบล็อกด้านบน การเปลี่ยนคบเพลิงที่ตำแหน่งเดิม การดับหลังสลับ 8 ครั้งภายใน 60 tick และการกลับมาหลัง 160 tick อย่าล้างประวัติ burnout เมื่อเปลี่ยนคบเพลิงโดยไม่มีหลักฐานจาก Java

**ไฟล์ที่แปลง** อยู่ใน [โฟลเดอร์ structure](../../assets/tests/datapacks/pumpkin-unit-test/data/pumpkin/structure) ได้แก่ `honey_pushed_sideways_drags_entities.nbt` และ `slime_pushed_up_launches_entities.nbt` ใช้ `DataFixTypes.STRUCTURE.updateToCurrentVersion` และ `NbtUtils.addCurrentDataVersion` เปรียบเทียบ compound กับต้นฉบับที่ปรับเฉพาะ DataVersion แล้วเท่ากัน ไม่ได้ลดความเข้มงวดของตัวโหลดหรือแก้เงื่อนไขผ่านเทสต์

**วิธีรันชุดเดิม** เริ่มจากราก checkout หลัง build เซิร์ฟเวอร์แล้ว สร้างโฟลเดอร์ใหม่ทุกครั้งเพื่อลดผลจากข้อมูลโลกเก่า คัดลอก XML เก็บพร้อม SHA

```powershell
$exe = (Resolve-Path "target/debug/pumpkin.exe").Path
$packs = (Resolve-Path "assets/tests/datapacks").Path
$results = Join-Path ([IO.Path]::GetTempPath()) ("vantage-tests-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $results | Out-Null
git rev-parse HEAD | Set-Content (Join-Path $results "commit.txt")
$cases = @(
    "honey_pushed_sideways_drags_entities",
    "slime_pushed_up_launches_entities",
    "redstone_parity_comparator_rejects_observer_pulse",
    "redstone_parity_half_adder_truth_table",
    "redstone_parity_t_flip_flop_dropper_hopper",
    "redstone_parity_*"
)
Push-Location $results
try {
    foreach ($case in $cases) {
        $label = $case.Replace("*", "group")
        & $exe --tests "pumpkin:$case" --packs "$packs" --universe "world-$label" --repeatCount 4 --report "$label.xml" *> "$label.log"
        "$label exit=$LASTEXITCODE" | Add-Content status.txt
    }
} finally { Pop-Location }
$results
```

เมื่อผ่านรอบสั้น ให้ใช้ `--verify` แทน `--repeatCount 4` สำหรับแต่ละเทสต์ที่แก้และใช้ universe ใหม่ [ตัวรัน](../../crates/pumpkin/src/game_test_server.rs) จะรัน 100 ชุดต่อทิศครบ 4 ทิศ แยกกรณีที่ล้มเหลวเฉพาะตำแหน่งด้วยการจดพิกัดโลกและพิกัดภายใน chunk ของ START, ตัวตรวจ, ลูกสูบและบล็อกปลายทาง เปรียบเทียบผลเมื่อเลื่อนวงจรข้าม x หรือ z จาก 15 ไป 16

| อาการในรุ่นเดิม | จะเปิดตรวจที่ใดต่อ |
|---|---|
| `redstone_parity_comparator_rejects_observer_pulse` ที่ tick 16 คาด 34971 ได้ 34973 รันเดี่ยวผ่าน 8/8 | [redstone_computers.rs](../../crates/pumpkin-core/src/server/builtin_test_functions/redstone_computers.rs) เทียบลำดับ observer → comparator → copper bulb ระหว่างกลุ่มกับเดี่ยว |
| ทดสอบกลุ่มก่อนแก้ 32 รายการ พบ half adder ที่ tick 54 และ T flip-flop ที่ tick 16 คาด 11626 ได้ 11627 | [redstone_contraptions.rs](../../crates/pumpkin-core/src/server/builtin_test_functions/redstone_contraptions.rs) ตรวจ tick ของหลอดไฟ ลำดับ hopper/dropper และการแจ้งเพื่อนบ้านโดยคง assertion เดิม |
| `push_12` หมดเวลา 40 tick แต่ `delayed_push_12` ผ่าน | ใช้ชุด 6 วงจรในภาคผนวก แยกปัญหาจาก START ออกจากขีดจำกัดพิสตันด้วย `push_13` และทดสอบตัวรับข้าม chunk |

## 4. ลำดับรับงานต่อและเกณฑ์ปิดงาน

| ลำดับ | งาน | หลักฐานที่ต้องเก็บก่อนปิด |
|---|---|---|
| 1 | ยืนยันว่า build ตัวเซิร์ฟเวอร์จาก SHA ที่จะใช้งานได้ รันเทสต์กว้างและ Clippy | เวอร์ชัน compiler, commit, exit code, จำนวนผ่าน/ไม่ผ่าน/ข้าม แยกข้อผิดพลาดเดิมจากที่เพิ่มมา |
| 2 | ตรวจความเสี่ยงต่อข้อมูลโลกก่อนนำไปใช้งาน | โลกสำเนาหลัง save → stop → start สองรอบ งานไม่หาย ไม่ทำซ้ำ RNG ต่อจากลำดับเดิม Java อ่าน NBT ที่เขียนกลับได้ |
| 3 | รันวงจร 6 แบบและ GameTest ในหัวข้อ 3.7 | XML แยกตามระบบและ rotation พร้อม tick ของสัญญาณ ค่าคาดหวังที่เป็น FAIL ให้ระบุสาเหตุด้วย |
| 4 | ปิดช่องว่างของ `/time` | เทียบ marker, การเรียกซ้ำ, clock ของมิติ, ค่าคืนของ command block, packet และสถานะหลัง restart |
| 5 | ตรวจผลข้างเคียงของการต่อสู้และโลก | เปรียบเทียบ client จริงกับ Java, ฟ้าผ่า, การแปลงร่าง, item drop และ [chunk dump](../../crates/pumpkin-world/src/generation/proto_chunk_test) รวมการทดสอบประสิทธิภาพก่อนและหลัง |
| 6 | ตรวจการทำงานหลาย region และปลั๊กอิน | ทดสอบ scheduler เปิด/ปิด × PatchBukkit เปิด/ปิด ตรวจว่าเส้นทางใดถูกเรียกจริง ดูการย้าย entity ข้ามขอบและคิวที่ครบกำหนดขณะย้าย |
| 7 | ตรวจหัวข้อที่รายงานต้นทางยังมีหลักฐานไม่พอ | แยก Inventory, Recipe Book, Knowledge Book, การตาย, Container, Breeze, Warden, spawning, Ender Pearl, Farmland และบล็อกตกผ่านของเหลวเป็นกรณีเล็กก่อนเปิดงานแก้ |

สิ่งที่ไม่ควรย้ายจาก Kabocha โดยอัตโนมัติคือการตั้งชื่อ random sequence, เงื่อนไข Bad Omen, การหน่วงลาวา, ประวัติ torch burnout และลำดับหยุด sprint หรือ step ก่อน tick freeze จุดเหล่านี้ Vantage มีพฤติกรรมตรงกับ Java ในขอบเขตที่ตรวจไว้แล้ว ดูเหตุผลในรายงานต้นทางก่อนตัดสินใจเปลี่ยน

### วิธีบันทึกผลรอบต่อไป

เก็บข้อมูลต่อไปนี้ไว้ในรายงานหรือแนบไฟล์กับระบบจัดเก็บของโครงการ หลีกเลี่ยงการอ้างถึงพาธชั่วคราวของเครื่องใดเครื่องหนึ่งเพียงอย่างเดียว

```text
Vantage SHA / Java version / DataVersion / pack format
OS / rustc -Vv / cargo -V / JDK / build flags
ชื่อเคส / วิธีเรียก / seed / มิติ / ตำแหน่ง / rotation
datapack ที่เปิด / game rules / plugin / region scheduler ที่ทำงานจริง
ผล Java / ผล Vantage / tick แรกที่ต่าง / ทำซ้ำได้กี่ครั้ง
ตำแหน่ง XML หรือบันทึกที่แนบ / สถานะ / งานต่อไป
```

### หากต้องย้อนกลับ

เก็บสำเนาโลกก่อนเปลี่ยน revision และอย่าให้สอง process เขียนโลกเดียวกัน หากเกิดปัญหาหลังย้าย ให้หยุดเซิร์ฟเวอร์ เก็บโลกที่แสดงอาการไว้แยกเพื่อวิเคราะห์ แล้วทดสอบ binary เดิมคู่กับสำเนาโลกก่อนเปลี่ยน รุ่นเดิมอาจไม่อ่านสถานะคิวและการสุ่มที่เพิ่งบันทึก จึงไม่ควรสลับเฉพาะ binary แล้วสันนิษฐานว่าข้อมูลย้อนกลับครบ การแก้ประวัติ Git ที่เผยแพร่แล้วควรใช้คอมมิตแก้กลับเฉพาะส่วนและตรวจ dependency ระหว่างคอมมิต

**ขอบเขตการส่งต่อ** รายงานนี้ติดตามงานที่อ้างอิง Vanilla 26.4.1 ไม่มีข้อสรุปว่า Vantage เหมือน Vanilla ทั้งเกมหรือเข้ากันได้ครบกับ Paper/Folia ข้อมูลที่ต้องใช้เริ่มตรวจซ้ำอยู่ใน repository และภาคผนวก ไม่จำเป็นต้องกลับไปเปิดบทสนทนาเดิม
