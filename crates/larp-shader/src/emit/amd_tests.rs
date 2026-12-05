//! Tests of the AMD port's translator switches (`LARP_RDNA_FLOAT`,
//! `LARP_LOOP_LIMIT_KEEP`, `LARP_EARLY_DEPTH`), ported from our AMD VIctory fork.
//! CPU only: a program is written as console machine words, translated, and
//! its DXIL compared; no device is made. Where the Windows SDK's `dxil.dll`
//! and `dxc.exe` are installed the DXIL is validated and read as text too.

use super::container::{self, SigElement};
use super::{HostShader, lower, rdna};
use crate::dxbc::{Container, FourCC};
use crate::native::{HwStage, NativeProgram, PsInput, StageIo, Usage};
use crate::{ShaderError, io, ir, resource, structure};

const PERSP_CENTER: u32 = 1 << 1;
const S_ENDPGM: u32 = 0xBF81_0000;
/// Operand codes of constants: 0.0, 1.0, -1.0.
const ZERO: u32 = 128;
const ONE: u32 = 242;
const MINUS_ONE: u32 = 243;

/// A container of `parts` (the header's digest left zero: nothing reads it).
fn dxbc(parts: &[(FourCC, &[u8])]) -> Vec<u8> {
    let table = 0x20 + 4 * parts.len();
    let total = table + parts.iter().map(|(_, d)| 8 + d.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"DXBC");
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    let mut offset = table;
    for (_, d) in parts {
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += 8 + d.len();
    }
    for (fourcc, d) in parts {
        out.extend_from_slice(&fourcc.0);
        out.extend_from_slice(&(d.len() as u32).to_le_bytes());
        out.extend_from_slice(d);
    }
    out
}

fn element(name: &str, kind: u8, row: Option<u32>, cols: u8) -> SigElement {
    SigElement {
        name: name.into(),
        index: 0,
        kind,
        comp: 9,
        interp: 0,
        row,
        col: 0,
        cols,
        usage: 0,
        half: false,
    }
}

/// Translates a pixel program with the input VGPRs `input_addr` enables, one
/// float4 TEXCOORD0 attribute (attr 0, row 0), the outputs `outputs` and the
/// console's `DB_SHADER_CONTROL` word `db`.
fn pixel_with(words: &[u32], input_addr: u32, outputs: &[SigElement], db: u32) -> Result<HostShader, ShaderError> {
    let native = NativeProgram {
        stage: HwStage::Ps,
        wave64: false,
        vgprs: 8,
        layout: vec![],
        used: vec![],
        io: StageIo::Ps {
            inputs: vec![PsInput {
                usage: Usage::Generic,
                row: 0,
                mask: 0b1111,
                attr: 0,
                flat: false,
                fp16: false,
                pack2: false,
                row2: 0,
            }],
            input_addr,
            db_shader_control: db,
            patches: vec![],
        },
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let isg1 = container::signature(&[element("TEXCOORD", 0, Some(0), 4)], true);
    let osg1 = container::signature(outputs, false);
    let bytes = dxbc(&[(FourCC::ISG1, &isg1), (FourCC::OSG1, &osg1)]);
    let c = Container::parse(&bytes).unwrap();
    let p = ir::build(&native.patched_code(), native.wave64, native.vgprs)?;
    let res = resource::track(&p, &native.layout, native.stage, None)?;
    let io = io::raise(&p, &native)?;
    let st = structure::structure(&p)?;
    super::emit(&c, &native, &p, &st, &io, &res)
}

fn target() -> SigElement {
    let mut target = element("SV_Target", 16, Some(0), 4);
    target.usage = 15;
    target
}

/// [`pixel_with`] writing one render target, with no `DB_SHADER_CONTROL` bit.
fn pixel(words: &[u32]) -> Result<HostShader, ShaderError> {
    pixel_with(words, PERSP_CENTER, &[target()], 0)
}

/// `exp mrt0, v<r>, v<r>, v<r>, v<r> done vm`.
fn exp_mrt0(r: u32) -> [u32; 2] {
    [0xF800_180F, r * 0x0101_0101]
}

/// A pixel program that reads TEXCOORD0.x into v2 and TEXCOORD0.y into v4,
/// runs `body` and writes v2 to the target.
fn float_program(body: &[u32]) -> Vec<u32> {
    let mut words = vec![
        0xC808_0000, // v_interp_p1_f32 v2, v0, attr0.x
        0xC809_0001, // v_interp_p2_f32 v2, v1, attr0.x
        0xC810_0100, // v_interp_p1_f32 v4, v0, attr0.y
        0xC811_0101, // v_interp_p2_f32 v4, v1, attr0.y
    ];
    words.extend_from_slice(body);
    words.extend(exp_mrt0(2));
    words.push(S_ENDPGM);
    words
}

/// VOP2 `<op> v2, <src0>, v<src1>` (`src0` an operand code: 256 + n is v<n>).
fn vop2(op: u32, src0: u32, src1: u32) -> u32 {
    op << 25 | 2 << 17 | src1 << 9 | src0
}

/// VOP1 `<op> v2, v2`.
fn vop1(op: u32) -> u32 {
    0x7E00_0000 | 2 << 17 | op << 9 | (256 + 2)
}

/// VOP3 `<op> v2, <a>, <b>, <c>` (operand codes).
fn vop3(op: u32, a: u32, b: u32, c: u32) -> [u32; 2] {
    [0x35 << 26 | op << 16 | 2, a | b << 9 | c << 18]
}

const V2: u32 = 256 + 2;
const V4: u32 = 256 + 4;
const V_MUL_LEGACY: u32 = 0x07;
const V_MUL: u32 = 0x08;
const V_MIN: u32 = 0x0F;
const V_MAX: u32 = 0x10;
const V_FRACT: u32 = 0x20;
const V_MED3: u32 = 0x157;

/// `body` translated as on a host with these [`rdna`] bits (`None`: as the
/// process is, a host that is no RDNA card).
fn with_rdna(bits: Option<u32>, body: &[u32]) -> Vec<u8> {
    lower::TEST_RDNA.set(bits);
    let shader = pixel(&float_program(body));
    lower::TEST_RDNA.set(None);
    shader.expect("the program translates").dxil
}

fn validate(dxil: &[u8]) {
    if let Ok(mut v) = super::validator::Validator::load(super::validator::Validator::default_path().as_deref()) {
        v.validate(&mut dxil.to_vec()).expect("the DXIL validates");
    }
}

/// The LLVM text `dxc -dumpbin` prints for a DXIL container, where dxc.exe is
/// installed beside the validator.
fn dump_dxil(container: &[u8]) -> Option<String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dxc = super::validator::Validator::default_path()?.with_file_name("dxc.exe");
    if !dxc.exists() {
        return None;
    }
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("larp-amd-tests-{}-{n}.dxil", std::process::id()));
    std::fs::write(&file, container).ok()?;
    let out = std::process::Command::new(dxc).arg("-dumpbin").arg(&file).output().ok()?;
    let _ = std::fs::remove_file(&file);
    assert!(out.status.success(), "dxc -dumpbin failed: {}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether two translations are the same bytes (said without printing them).
#[track_caller]
fn same(a: &[u8], b: &[u8], what: &str) {
    assert!(a == b, "{what}: the translations differ ({} and {} bytes)", a.len(), b.len());
}

#[track_caller]
fn differ(a: &[u8], b: &[u8], what: &str) {
    assert!(a != b, "{what}: the translations are the same ({} bytes)", a.len());
}

/// How often `what` is in `text`.
fn count(text: &str, what: &str) -> usize {
    text.matches(what).count()
}

/// Each of the console's float instructions `LARP_RDNA_FLOAT` names is
/// written shorter for an RDNA host, by its own bit alone, and exactly as
/// before on every other host and with the bit clear.
#[test]
fn rdna_forms_are_written_for_an_rdna_host_alone() {
    let bodies: [(&str, Vec<u32>, u32); 7] = [
        ("max", vec![vop2(V_MAX, V2, 4)], rdna::MAX_MIN),
        ("min", vec![vop2(V_MIN, V2, 4)], rdna::MAX_MIN),
        ("med3 0 1", vop3(V_MED3, V2, ZERO, ONE).to_vec(), rdna::MED3),
        ("med3 1 0", vop3(V_MED3, ONE, V2, ZERO).to_vec(), rdna::MED3),
        ("med3 1 -1", vop3(V_MED3, ONE, MINUS_ONE, V2).to_vec(), rdna::MED3),
        ("fract", vec![vop1(V_FRACT)], rdna::FRACT),
        ("mul_legacy", vec![vop2(V_MUL_LEGACY, V2, 4)], rdna::LEGACY),
    ];
    for (name, body, bit) in bodies {
        let other = with_rdna(None, &body);
        let off = with_rdna(Some(0), &body);
        let on = with_rdna(Some(rdna::ALL), &body);
        same(&other, &off, &format!("{name}: no bits and a host that is no RDNA card"));
        differ(&on, &off, &format!("{name}: on and off"));
        // (a legacy product of two unknown values is more operations in the text and one
        // comparison fewer: the driver makes one instruction of the minimum of magnitudes)
        if bit != rdna::LEGACY {
            assert!(on.len() < off.len(), "{name}: the RDNA form is no shorter ({} and {})", on.len(), off.len());
        }
        same(&with_rdna(Some(bit), &body), &on, &format!("{name}: its own bit alone"));
        same(&with_rdna(Some(rdna::ALL & !bit), &body), &off, &format!("{name}: every other bit"));
        validate(&on);
        validate(&off);
    }
}

/// The RDNA forms as the instructions they are (read as text where dxc.exe is
/// installed): a maximum is one FMax with no select for the zeros, a fraction
/// one Frc, a median between two ordered constants an FMax and an FMin, a
/// legacy product one product and one comparison.
#[test]
fn rdna_forms_are_the_hosts_single_operations() {
    let text = |bits: u32, body: &[u32]| dump_dxil(&with_rdna(Some(bits), body));
    let Some(max_off) = text(0, &[vop2(V_MAX, V2, 4)]) else {
        eprintln!("no dxc.exe; the DXIL text check skipped");
        return;
    };
    let all = rdna::ALL;
    let max_on = text(all, &[vop2(V_MAX, V2, 4)]).unwrap();
    assert_eq!(count(&max_off, " select "), 1, "spelled out: the zeros' select\n{max_off}");
    assert_eq!(count(&max_on, " select "), 0, "{max_on}");
    assert_eq!(count(&max_on, "@dx.op.binary.f32(i32 35"), 1, "{max_on}");
    let fract_on = text(all, &[vop1(V_FRACT)]).unwrap();
    assert_eq!(count(&fract_on, "@dx.op.unary.f32(i32 22"), 1, "{fract_on}");
    assert_eq!(count(&fract_on, " select ") + count(&fract_on, " fcmp "), 0, "{fract_on}");
    let med3_on = text(all, &vop3(V_MED3, V2, ZERO, ONE)).unwrap();
    assert_eq!(count(&med3_on, "@dx.op.binary.f32(i32 35"), 1, "{med3_on}");
    assert_eq!(count(&med3_on, "@dx.op.binary.f32(i32 36"), 1, "{med3_on}");
    assert_eq!(count(&med3_on, " select "), 0, "{med3_on}");
    // A median of three values that are no constants is spelled out on every host.
    let three = vop3(V_MED3, V2, V4, V2);
    same(&with_rdna(Some(rdna::MED3), &three), &with_rdna(Some(0), &three), "a median of no constants");
    let legacy_off = text(0, &[vop2(V_MUL_LEGACY, V2, 4)]).unwrap();
    let legacy_on = text(all, &[vop2(V_MUL_LEGACY, V2, 4)]).unwrap();
    assert_eq!(count(&legacy_off, " fcmp "), 2, "{legacy_off}");
    assert_eq!(count(&legacy_on, " fcmp "), 1, "{legacy_on}");
    assert_eq!(count(&legacy_on, " fmul "), 1, "{legacy_on}");
}

/// A legacy product that cannot differ from a plain one is the plain product
/// on an RDNA host, bit for bit the translation of `v_mul_f32`: by a constant
/// that is a number and not 0, and of two values that are numbers whatever
/// the program reads (here saturated ones).
#[test]
fn rdna_legacy_products_that_are_plain_are_written_plain() {
    let by = |op: u32| with_rdna(Some(rdna::LEGACY), &[vop2(op, MINUS_ONE, 2)]);
    same(&by(V_MUL_LEGACY), &by(V_MUL), "by -1.0");
    // (v_max_f32 with the clamp bit: saturated, so a number in 0..=1)
    let saturated = |r: u32| {
        let [w0, w1] = vop3(0x100 + V_MAX, 256 + r, 256 + r, 0);
        [w0 & !0xFF | r | 1 << 15, w1]
    };
    let of = |op: u32| {
        let mut body = saturated(2).to_vec();
        body.extend(saturated(4));
        body.push(vop2(op, V2, 4));
        with_rdna(Some(rdna::LEGACY), &body)
    };
    same(&of(V_MUL_LEGACY), &of(V_MUL), "of two saturated values");
    // By 0.0 the legacy product is 0 whatever the other is: not plain.
    let by_zero = |op: u32| with_rdna(Some(rdna::LEGACY), &[vop2(op, ZERO, 2)]);
    differ(&by_zero(V_MUL_LEGACY), &by_zero(V_MUL), "by 0.0");
}

/// `LARP_RDNA_FLOAT`'s value: every form when it is unset or unreadable, the
/// named bits otherwise, none for 0.
#[test]
fn rdna_float_switch_values() {
    let parse = |v: Option<&str>| super::parse_set(v, rdna::ALL, rdna::ALL);
    assert_eq!(parse(None), rdna::ALL);
    assert_eq!(parse(Some("0")), 0);
    assert_eq!(parse(Some(" 5 ")), rdna::MAX_MIN | rdna::MED3);
    assert_eq!(parse(Some("0xA")), rdna::LEGACY | rdna::FRACT);
    assert_eq!(parse(Some("255")), rdna::ALL);
    assert_eq!(parse(Some("on")), rdna::ALL);
    assert_eq!(rdna::ALL, rdna::MAX_MIN | rdna::LEGACY | rdna::MED3 | rdna::FRACT);
}

/// A pixel loop closed by a plain jump (`s_branch` back to its header): the
/// form the loop limit cuts by leaving the program (`abort_block`).
fn looped_pixel() -> Vec<u32> {
    let [e0, e1] = exp_mrt0(2);
    vec![
        0x7E04_0300, // v_mov_b32 v2, v0
        e0,
        e1,          // exp mrt0, v2, v2, v2, v2 done vm
        0xBF82_0000, // s_branch +0: to the loop header
        0x7E04_0300, // v_mov_b32 v2, v0 (header)
        0xBF82_0000, // s_branch +0: to the latch
        0xBF82_FFFD, // s_branch -3: back to the header
        S_ENDPGM,
    ]
}

/// `words` translated with `LARP_LOOP_LIMIT_KEEP` as `keep` (`None`: as the
/// process has it, unset).
fn with_keep(keep: Option<bool>, words: &[u32]) -> Vec<u8> {
    super::LOOP_KEEP_HERE.set(keep);
    let shader = pixel(words);
    super::LOOP_KEEP_HERE.set(None);
    shader.expect("the program translates").dxil
}

/// The loop limit's exit in a pixel program with `LARP_LOOP_LIMIT_KEEP`: off
/// (and unset), the translation kills the lane as before (`dx.op.discard`);
/// on, the lane leaves with no `discard` and keeps what it wrote, and the
/// limit's count (128 iterations for a pixel) still ends the loop. A program
/// without such a loop is the same either way. (The text checks are skipped
/// without dxc.exe.)
#[test]
fn a_pixel_loop_leaves_without_a_discard_when_the_switch_keeps_it() {
    let unset = with_keep(None, &looped_pixel());
    let off = with_keep(Some(false), &looped_pixel());
    let on = with_keep(Some(true), &looped_pixel());
    same(&unset, &off, "unset and off");
    differ(&on, &off, "on and off");
    validate(&on);
    validate(&off);
    let plain = float_program(&[vop2(V_MUL, V2, 4)]);
    same(&with_keep(Some(true), &plain), &with_keep(Some(false), &plain), "a program without a loop");
    let (Some(off_text), Some(on_text)) = (dump_dxil(&off), dump_dxil(&on)) else {
        eprintln!("no dxc.exe; the loop limit's DXIL text check skipped");
        return;
    };
    assert!(off_text.contains("dx.op.discard"), "off: the limit does not kill the lane\n{off_text}");
    assert!(!on_text.contains("dx.op.discard"), "on: the limit still discards\n{on_text}");
    // The hang guard: the counter is still compared and the loop ends at it.
    assert!(on_text.contains("icmp ult i32"), "on: the limit's count is not compared\n{on_text}");
    assert!(on_text.contains(", 128"), "on: a pixel loop no longer stops at 128\n{on_text}");
    assert!(on_text.contains("ret void"), "on: the lane does not leave\n{on_text}");
}

/// The console's `DB_SHADER_CONTROL.DEPTH_BEFORE_SHADER` (bit 12) reaches the
/// DXIL as `ShaderFlags.ForceEarlyDepthStencil` for a program that exports
/// neither depth, stencil nor coverage (Direct3D 12's rule), as before the
/// switch; with `LARP_EARLY_DEPTH=0` a program with the bit translates
/// exactly as one without it.
#[test]
fn a_pixel_program_tested_before_it_runs_declares_early_depth_unless_switched_off() {
    // v_mov_b32 v0, 1.0; exp mrt0 v0, v0, v0, v0 done vm; s_endpgm
    let color = [0x7E00_02F2u32, 0xF800_180F, 0x0000_0000, S_ENDPGM];
    // v_mov_b32 v0, 1.0; exp mrtz v0, off, off, off done vm; s_endpgm
    let depth = [0x7E00_02F2u32, 0xF800_1881, 0x0000_0000, S_ENDPGM];
    let out = |name: &str, kind: u8, cols: u8| {
        // A render target has a register; depth and stencil do not.
        let mut e = element(name, kind, (kind == 16).then_some(0), cols);
        e.usage = (1 << cols) - 1;
        e
    };
    let emitted = |on: Option<bool>, words: &[u32], out: SigElement, db: u32| {
        super::EARLY_DEPTH_HERE.set(on);
        let shader = pixel_with(words, 0, &[out], db);
        super::EARLY_DEPTH_HERE.set(None);
        shader.expect("the program translates").dxil
    };
    let late = emitted(Some(true), &color, out("SV_Target", 16, 4), 0x50);
    let early = emitted(Some(true), &color, out("SV_Target", 16, 4), 0x1050);
    differ(&late, &early, "with and without the console's bit");
    validate(&early);
    // Unset is on: this translator declared the flag before the switch existed.
    same(&emitted(None, &color, out("SV_Target", 16, 4), 0x1050), &early, "unset and on");
    // Off: the bit makes no difference at all.
    same(&emitted(Some(false), &color, out("SV_Target", 16, 4), 0x1050), &late, "off, a program with the bit");
    same(&emitted(Some(false), &color, out("SV_Target", 16, 4), 0x50), &late, "off, a program without the bit");
    // A depth export forbids the flag (the shader decides depth).
    same(
        &emitted(Some(true), &depth, out("SV_Depth", 17, 1), 0x1051),
        &emitted(Some(true), &depth, out("SV_Depth", 17, 1), 0x51),
        "a depth export with and without the bit",
    );
    // The rule alone: the bit, and no export of depth, stencil or coverage.
    let ps = |db| StageIo::Ps {
        inputs: vec![],
        input_addr: 0,
        db_shader_control: db,
        patches: vec![],
    };
    assert!(lower::early_depth(&ps(0x1450), &[]));
    assert!(lower::early_depth(&ps(0x1010), &[]));
    assert!(!lower::early_depth(&ps(0x0450), &[]));
    assert!(!lower::early_depth(&ps(0x1012), &[]));
    assert!(!lower::early_depth(&ps(0x1150), &[]));
    assert!(!lower::early_depth(&ps(0x1050), &[out("SV_StencilRef", 20, 1)]));
    assert!(!lower::early_depth(&ps(0x1051), &[]));
    assert!(!lower::early_depth(&ps(0x1050), &[out("SV_Coverage", 14, 1)]));
    assert!(!lower::early_depth(&StageIo::None, &[]));
}
