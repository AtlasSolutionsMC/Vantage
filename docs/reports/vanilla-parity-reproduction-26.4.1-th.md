# ภาคผนวกสำหรับทำซ้ำผล Vanilla 26.4.1

[กลับไปที่สถานะการย้ายระบบ](vanilla-parity-migration-26.4.1-th.md) · [รายงานเปรียบเทียบเดิม](vanilla-parity-26.4.1-th.md)

เอกสารนี้เก็บวิธีสร้างข้อมูลอ้างอิงที่เคยอยู่ในพื้นที่ทำงานชั่วคราว ตัวอย่างทั้งหมดใช้โฟลเดอร์ทดสอบว่างแยกจากโฟลเดอร์เซิร์ฟเวอร์จริง ไม่ต้องนำโลกผู้เล่นหรือกุญแจเข้าถึงระบบมาใช้ ตัวอย่าง Java เรียกคลาสจากเซิร์ฟเวอร์ที่ผู้ทดสอบจัดหาเอง ไม่ได้แนบไบนารีของเกมหรือซอร์สที่ถอดจากเกม

## 1. เตรียมไฟล์บนเครื่องใหม่

ใช้ PowerShell 7, Java 25 ที่มี `javac` และ Node.js สำหรับตัวสร้างวงจร เริ่มที่ราก repository หลัง build ตามรายงานหลัก ตั้ง `$jar` เป็นพาธไฟล์ server.jar ของ Vanilla 26.4.1 ฉบับดาวน์โหลดเต็ม ระบบ build ของ Vantage ใช้ไฟล์เต็ม ส่วนโปรแกรม Java ด้านล่างใช้ JAR ภายในและไลบรารีที่มากับไฟล์เต็ม

```powershell
$repo = (Get-Location).Path
$exe = (Resolve-Path "target/debug/pumpkin.exe").Path
$jar = (Resolve-Path "C:/path/to/server-26.4.1.jar").Path
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA1).Hash -ne "20079A472E74225DC17F924AE69EB7710B372F58") {
    throw "Unexpected server bundle. Check the Minecraft version."
}
$lab = Join-Path ([IO.Path]::GetTempPath()) ("parity-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $lab | Out-Null
Set-Location $lab
jar xf $jar META-INF/versions META-INF/libraries
$inner = (Resolve-Path "META-INF/versions/26.4.1/server-26.4.1.jar").Path
$libs = Get-ChildItem META-INF/libraries -Recurse -Filter "*.jar" | ForEach-Object FullName
$cp = (@(".", $inner) + $libs) -join [IO.Path]::PathSeparator
```

บันทึกโค้ดแต่ละส่วนตามชื่อไฟล์ในหัวข้อไว้ใน `$lab` หรือใช้คำสั่งนี้ดึงบล็อกโค้ดจากเอกสารที่ clone มาโดยตรง ตรวจเนื้อหาก่อนรัน คำสั่งนี้สร้างไฟล์ต้นฉบับเท่านั้น

```powershell
$doc = Get-Content -Raw -Encoding utf8 (Join-Path $repo "docs/reports/vanilla-parity-reproduction-26.4.1-th.md")
foreach ($file in @("StructureProbe.java", "QueueProbe.java", "DataProbe.java", "circuits.js")) {
    $pattern = '(?ms)^### ' + [regex]::Escape($file) + '\s+\x60{3}\w+\r?\n(.*?)\r?\n\x60{3}'
    $match = [regex]::Match($doc, $pattern)
    if (!$match.Success) { throw "Missing code for $file" }
    Set-Content -LiteralPath (Join-Path $lab $file) -Value $match.Groups[1].Value -Encoding utf8NoBOM
}
```

ใช้ `javac -proc:none -cp "$cp" StructureProbe.java QueueProbe.java DataProbe.java` แล้วเรียกทีละโปรแกรมตามหัวข้อถัดไป ถ้าใช้ worktree ที่ยังไม่มีเอกสาร ให้ตั้ง `$repo` เป็นพาธ clone ที่มีภาคผนวกนี้ โดยคง `$exe` ชี้ไปยัง binary ของ revision ที่ต้องการทดสอบ หากใช้ Linux ให้เลือก `target/debug/pumpkin` และตัวคั่น classpath ตามระบบ

## 2. ความถี่การวางโครงสร้าง

รัน `java -cp "$cp" StructureProbe` จะได้ `frequency-264.tsv` จำนวน 26,896 แถว แต่ละแถวเป็นชื่อวิธี, `seed,x,z` และค่า `true` หรือ `false` คั่นด้วย tab โปรแกรมตรวจด้วยว่าผลจาก placement และการเรียกตัวลดความถี่โดยตรงตรงกัน

### StructureProbe.java

```java
import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.levelgen.structure.placement.AbstractSpreadingStructurePlacement.FrequencyReductionMethod;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadType;
import net.minecraft.core.Vec3i;
import java.util.Optional;
class StructureProbe {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        try (PrintWriter out=new PrintWriter("frequency-264.tsv")) {
            for(var method:FrequencyReductionMethod.values()) {
                int salt=switch(method){case DEFAULT->1234567;case LEGACY_TYPE_1->165745296;default->0;};
                float chance=switch(method){case DEFAULT->0.5F;case LEGACY_TYPE_1->0.2F;case LEGACY_TYPE_2->0.01F;case LEGACY_TYPE_3->0.004F;};
                var placement=new RandomSpreadStructurePlacement(Vec3i.ZERO,method,chance,salt,Optional.empty(),1,0,RandomSpreadType.LINEAR);
                for(long seed:new long[]{4426,-25,0,19874387512L}) for(int x=-20;x<=20;x++) for(int z=-20;z<=20;z++) {
                    boolean ok = placement.applyAdditionalChunkRestrictions(x,z,seed);
                    if(ok!=method.shouldGenerate(seed,salt,x,z,chance)) throw new AssertionError("argument order");
                    out.println(method.getSerializedName()+"\t"+seed+","+x+","+z+"\t"+ok);
                }
            }
        }
    }
}
```

### เทียบทั้ง 26,896 ตำแหน่งกับ Rust จาก checkout ใหม่

ใช้สำเนา checkout สำหรับทดสอบเท่านั้น นำฟังก์ชันด้านล่างใส่ภายใน `mod tests` ของ [placement.rs](../../crates/pumpkin-world/src/generation/structure/placement.rs) เพื่อเข้าถึงฟังก์ชันภายในโดยไม่เปลี่ยน visibility แล้วตั้ง `$env:PARITY_TSV = Join-Path $lab "frequency-264.tsv"` และรัน `cargo test --locked -p pumpkin-world --lib compare_all_frequency_rows` จากรากสำเนานั้น ตรวจว่ามี 1 test จริงก่อนสรุปผล ฟังก์ชันนี้เป็นตัวอย่างสำหรับรันซ้ำ ไม่ได้อยู่ในชุดทดสอบถาวร

```rust
#[test]
fn compare_all_frequency_rows() {
    use super::FrequencyReductionMethod::*;
    let data = std::fs::read_to_string(std::env::var("PARITY_TSV").unwrap()).unwrap();
    let mut seen = std::collections::HashSet::new();
    for line in data.lines() {
        let mut row = line.split('\t');
        let name = row.next().unwrap();
        let mut coords = row.next().unwrap().split(',');
        let seed = coords.next().unwrap().parse::<i64>().unwrap();
        let x = coords.next().unwrap().parse::<i32>().unwrap();
        let z = coords.next().unwrap().parse::<i32>().unwrap();
        let expected = row.next().unwrap().parse::<bool>().unwrap();
        assert!(seen.insert((name, seed, x, z)), "{line}");
        let (method, salt, frequency) = match name {
            "default" => (None, 1_234_567, 0.5),
            "legacy_type_1" => (Some(LegacyType1), 165_745_296, 0.2),
            "legacy_type_2" => (Some(LegacyType2), 0, 0.01),
            "legacy_type_3" => (Some(LegacyType3), 0, 0.004),
            _ => panic!("{line}"),
        };
        assert_eq!(super::apply_frequency_reduction(method, seed, x, z, salt, frequency), expected, "{line}");
    }
    assert_eq!(seen.len(), 26_896);
}
```

สำหรับตรวจไฟล์อ้างอิง ให้แยกตามวิธี เรียง seed ตามลำดับ `4426, -25, 0, 19874387512` จากนั้นวน x ชั้นนอกและ z ชั้นใน จาก −20 ถึง 20 รวมปลายทั้งสอง แทน true ด้วย ASCII `1` และ false ด้วย `0` ต่อกัน 6,724 ไบต์โดยไม่มีตัวคั่นหรือขึ้นบรรทัดใหม่

| วิธี | จำนวน true | SHA-256 ของลำดับผล Java |
|---|---:|---|
| default | 3,384 | `76707eaeb68c6633f231a2d386589417de98c9cad61d0142282e186b1aa6643d` |
| legacy_type_1 | 1,753 | `7237412a9118926fb9a26981c5a57556e9079ed0ed78e06f296ebd4190ca11e1` |
| legacy_type_2 | 60 | `1c07126c0f284bce1dd817ed0dc77d3f33e4c2eef7671bfbc4d652b8a4b49bfc` |
| legacy_type_3 | 31 | `95d67be6a2fd7c283fd7cf6c6789632f369aa7cc96c268adf0d797f36de87587` |

## 3. ลำดับคิวจาก Java

รัน `java -cp "$cp" QueueProbe` แล้วเปิด `queue-264.tsv` ตัวเลขคือ tick ที่ต้องเรียก เครื่องหมาย `!` หมายถึงลบงาน ID เดิมทั้งหมดก่อนเพิ่มงานใหม่ X จะยกเลิก B ขณะทำงาน แต่ละ `|` ปิดหนึ่ง tick ตารางด้านล่างแยกช่องว่างออกจาก tick ที่มีงานชัดเจน

| คำสั่งจำลอง | tick 1 | tick 2 | tick 3 |
|---|---|---|---|
| A1 A1 | A | — | — |
| A1 B1 C1 D1 | ABCD | — | — |
| X1 B1 | X | — | — |
| A1 A2 | A | A | — |
| A1 B1 A2! | B | A | — |
| A2 C3 B1 | B | A | C |

### QueueProbe.java

```java
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.timers.*;
import com.mojang.serialization.MapCodec;
import java.io.*;

class QueueProbe {
    record Callback(String name) implements TimerCallback<StringBuilder> {
        public void handle(StringBuilder log,TimerQueue<StringBuilder> q,long t) {
            log.append(name);
            if(name.equals("X")) q.remove("B");
        }
        public MapCodec<Callback> codec(){ throw new UnsupportedOperationException(); }
    }
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        try (PrintWriter out=new PrintWriter("queue-264.tsv")) {
            for(var line : new String[]{"A1 A1","A1 B1 C1 D1","X1 B1","A1 A2","A1 B1 A2!","A2 C3 B1"}) {
                var q = new TimerQueue<StringBuilder>();
                var log = new StringBuilder();
                for(var spec : line.split(" ")) {
                    String name = spec.substring(0,1);
                    if (spec.endsWith("!")) q.remove(name);
                    q.schedule(name,Long.parseLong(spec.substring(1,2)),new Callback(name));
                }
                for(int i=1; i<=3; ++i) {q.tick(log,i); log.append('|');}
                out.println(line+"\t"+log);
            }
        }
    }
}
```

## 4. สร้างและอ่านไฟล์เซฟข้ามระบบ

`java -cp "$cp" DataProbe vanilla-save` สร้างไฟล์สองไฟล์ในโฟลเดอร์ทดลองใหม่ คำสั่งนี้เขียนทับไฟล์ชื่อเดิม จึงห้ามส่งพาธโลกจริงเข้าไป จากนั้นใช้ `java -cp "$cp" DataProbe vanilla-save read` เพื่ออ่านอย่างเดียว ผลอ่านจะแสดงรายการคิว สถานะการสุ่ม และเลขถัดไปสี่ค่าในหน่วยความจำ

การตรวจ Vantage ให้ปิดเซิร์ฟเวอร์ทดสอบก่อน คัดลอกไฟล์จาก `vanilla-save` เข้า `<world>/data/minecraft/` ของสำเนาโลกใหม่ที่อายุยังน้อยกว่า 1,000 tick เปิด Vantage แล้วสั่งบันทึกและปิดก่อนถึง tick 1,000 ใช้ `java -cp "$cp" DataProbe "<world>/data/minecraft" read` เปรียบเทียบกับต้นฉบับ ดูชนิด callback, ID, เวลา, ลำดับ และเลขถัดไป ห้ามเทียบไฟล์ gzip แบบ byte ต่อ byte เนื่องจากลำดับคีย์ใน compound อาจต่างกัน

ถ้าอายุโลกถึง 1,000 หรือ 1,001 แล้ว งานที่ครบกำหนดอาจถูกนำออกตามปกติ การทดลองนี้ไม่มีฟังก์ชัน demo ให้เรียกจริง ใช้ชุด scoreboard ในรายงานหลักเมื่อต้องการพิสูจน์ผลการเรียก

### DataProbe.java

```java
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.level.timers.*;
import net.minecraft.world.RandomSequences;
import net.minecraft.nbt.*;
import net.minecraft.resources.Identifier;
public class DataProbe {
  static CompoundTag load(Path dir, String name) throws Exception {
    return NbtIo.readCompressed(dir.resolve(name+".dat"),NbtAccounter.unlimitedHeap()).getCompoundOrEmpty("data");
  }
  static void save(Path dir, String name, Tag data) throws Exception {
    CompoundTag root = new CompoundTag(); root.putInt("DataVersion",5141); root.put("data",data);
    NbtIo.writeCompressed(root,dir.resolve(name+".dat"));
    System.out.println(name+"="+data);
  }
  public static void main(String[] args) throws Exception {
    SharedConstants.tryDetectVersion(); Bootstrap.bootStrap();
    Path dir=Path.of(args[0]); Files.createDirectories(dir);
    Identifier rng=Identifier.parse("minecraft:check");
    if(args.length==1) {
      var q = new TimerQueue<MinecraftServer>();
      q.schedule("demo:first",1000,new FunctionCallback(Identifier.parse("demo:first")));
      q.schedule("#demo:next",1000,new FunctionTagCallback(Identifier.parse("demo:next")));
      q.schedule("demo:late",1001,new FunctionCallback(Identifier.parse("demo:late")));
      save(dir,"scheduled_events",TimerQueue.CODEC.encodeStart(NbtOps.INSTANCE,q).getOrThrow());
      var r = new RandomSequences(); r.setSeedDefaults(-7,true,true); var g=r.get(rng,4426L);
      for (int i=0;i<3;i++) System.out.println("roll="+(g.nextInt(1000000)+1));
      save(dir,"random_sequences",RandomSequences.CODEC.encodeStart(NbtOps.INSTANCE,r).getOrThrow());
    } else {
      var q=TimerQueue.CODEC.parse(NbtOps.INSTANCE,load(dir,"scheduled_events")).getOrThrow();
      System.out.println("events="+TimerQueue.CODEC.encodeStart(NbtOps.INSTANCE,q).getOrThrow());
      var r=RandomSequences.CODEC.parse(NbtOps.INSTANCE,load(dir,"random_sequences")).getOrThrow();
      System.out.println("random="+RandomSequences.CODEC.encodeStart(NbtOps.INSTANCE,r).getOrThrow());
      var g=r.get(rng,4426L);
      for(int i=0;i<4;i++) System.out.println("roll="+(g.nextInt(1000000)+1));
    }
  }
}
```

## 5. สร้างวงจรเดียวกันให้ทั้งสองเซิร์ฟเวอร์

รันใน `$lab` สคริปต์นี้สร้างเฉพาะวงจรที่ใช้สืบปัญหา START และขีดจำกัดการดัน 12 บล็อก ใช้ DataVersion 5141, pack format 129.0, setup 10 tick และหมดเวลา 40 tick ตัวควบคุม `push_13` จะล้มเหลวถ้าพิสตันดันเกินขีดจำกัด

### circuits.js

```javascript
const fs=require('fs'),z=require('zlib');
const dir='shared/assets/tests/datapacks/parity',test=dir+'/data/compare/test_instance/', shape=dir+'/data/compare/structure/';
fs.mkdirSync(test,{recursive:true});fs.mkdirSync(shape,{recursive:true});
fs.writeFileSync(dir+'/pack.mcmeta',JSON.stringify({pack:{description:'Controlled redstone inputs',min_format:[129,0],max_format:[129,0]}}));
const int=n=>{let b=Buffer.alloc(4);b.writeInt32BE(n);return b};
const id=n=>Buffer.from([n]);
const str=s=>Buffer.concat([Buffer.from([0,s.length]),Buffer.from(s)]);
const tag=(n,k,...rest)=>Buffer.concat([id(n),str(k),...rest]);
const vec=(k,x,y,z)=>tag(9,k,id(3),int(3),int(x),int(y),int(z));
const text=(k,v)=>tag(8,k,str(v));
const comp=(k,...rest)=>tag(10,k,...rest,id(0));
function make(name,width,build){
    const palette=[],blocks=[],keys=[];
    function place(x,z,block,props={},y=1){
        let key=JSON.stringify([block,props]);
        let blockId=keys.indexOf(key);
        if(blockId<0){blockId=keys.length;keys.push(key);palette.push(Buffer.concat([text('id','minecraft:'+block),comp('properties',...Object.entries(props).map(([k,v])=>text(k,String(v)))),id(0)]))}
        let parts=[vec('pos',x,y,z),tag(3,'state',int(blockId))];
        if(block==='test_block') parts.push(comp('nbt',text('id','minecraft:test_block'),text('mode',props.mode),text('message','unexpected signal: '+name),tag(1,'powered',id(0)),comp('components')));
        blocks.push(Buffer.concat([...parts,id(0)]));
    }
    for(let x=0;x<width;x++)for(let z=0;z<5;z++)place(x,z,'stone',{},0);
    const control=(x,z,mode)=>place(x,z,'test_block',{mode});
    const rep=(x,z,delay,facing='west')=>place(x,z,'repeater',{facing,delay,powered:false,locked:false});
    const comparator=(x,z)=>place(x,z,'comparator',{facing:'west',mode:'compare',powered:false});
    control(1,2,'start');build({place,control,rep,comparator});
    const nbt=comp('',vec('size',width,4,5),tag(9,'palette',id(10),int(palette.length),...palette),tag(9,'entities',id(10),int(0)),tag(9,'blocks',id(10),int(blocks.length),...blocks),tag(3,'DataVersion',int(5141)));
    fs.writeFileSync(shape+name+'.nbt',z.gzipSync(nbt));
    fs.writeFileSync(test+name+'.json',JSON.stringify({type:'minecraft:block_based',environment:'minecraft:default',structure:'compare:'+name,max_ticks:40,setup_ticks:10}));
}
make('short_comparator',7,({control,rep,comparator})=>{
    comparator(2,2);control(3,2,'fail');rep(1,3,4,'north');control(1,4,'accept');
});
make('long_comparator',7,({control,rep,comparator})=>{rep(2,2,2);comparator(3,2);control(4,2,'accept')});
for(const n of [12,13]) make('push_'+n,19,({control,rep,place})=>{
    place(2,2,'piston',{facing:'east',extended:false});
    for(let i=1;i<n;i++)place(2+i,2,'stone');
    place(2+n,2,'redstone_block');control(4+n,2,n===12?'accept':'fail');
    if(n===13){rep(1,3,4,'north');control(1,4,'accept')}
});
for (const n of [12]) make('delayed_push_'+n,21,({control,rep,place})=>{
    rep(2,2,3);place(3,2,'piston',{facing:'east',extended:false});
    for(let i=1;i<n;i++)place(3+i,2,'stone');
    place(3+n,2,'redstone_block');control(5+n,2,n===13?'fail':'accept');
    if(n===13){rep(1,3,4,'north');rep(2,3,4);control(3,3,'accept')}
});
make('short_positive',6,({control,comparator})=>{comparator(2,2);control(3,2,'accept')});
```

ใช้ชื่อโฟลเดอร์ universe ใหม่ทุกครั้งและเก็บ XML ทั้งสองฉบับไว้

```powershell
node circuits.js
$packs = (Resolve-Path "shared/assets/tests/datapacks").Path
java -Xmx1G -cp "$cp" net.minecraft.gametest.Main --universe java-test --packs "$packs" --tests "compare:*" --repeatCount 4 --report java.xml
& $exe --universe vantage-test --packs "$packs" --tests "compare:*" --repeatCount 4 --report vantage.xml
```

| กรณี | ผลอ้างอิง Java | Vantage ก่อนแก้ |
|---|---|---|
| short_comparator | FAIL เพราะตรวจพบสัญญาณที่ tick 3 ทั้ง 4 ครั้ง | ผ่าน จึงพลาดสัญญาณ |
| short_positive | ACCEPT ทั้ง 4 ครั้ง | หมดเวลา |
| long_comparator | ACCEPT ทั้ง 4 ครั้ง | ผ่าน |
| push_12 | ACCEPT ทั้ง 4 ครั้ง | หมดเวลา |
| delayed_push_12 | ACCEPT ทั้ง 4 ครั้ง | ผ่าน |
| push_13 | ACCEPT ผ่านเส้นหน่วงทั้ง 4 ครั้ง | ผ่าน |

`short_comparator` ตั้งใจต่อปลาย comparator เข้าบล็อก FAIL และใช้ repeater เป็นทางไป ACCEPT จึงคาดว่า exit code ของทั้งชุดจะไม่เป็นศูนย์ ตรวจข้อความและ tick เป็นรายกรณี ถ้าต้องการชุดที่คาดว่าผ่านทั้งหมดให้เลือกกรณีบวกทีละชื่อ อย่าเปลี่ยนเงื่อนไขของไฟล์ที่กำลังใช้เทียบ Java รายงานของ Vantage อาจรวมหลายรอบไว้ที่ `attempts` ของ testcase เดียว ให้ตรวจค่านี้ด้วย

หากเวลาที่รายงานต่างกัน ให้บันทึก tick ที่ START ถูกเรียก, สถานะ powered ก่อนประมวลผล comparator, block tick ที่ครบกำหนด, เหตุการณ์พิสตัน และ tick ที่ตัวรับเปลี่ยนสถานะก่อนเทียบการนับ tick ของ GameTest ทั้งสองระบบ
