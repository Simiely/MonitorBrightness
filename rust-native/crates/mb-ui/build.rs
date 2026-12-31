//! 把仓库里的 assets/MonitorBrightness.ico 编译成 Windows 资源（.res）并链接进 exe，
//! 使窗口/任务栏/托盘可以直接用 LoadIconW(..., MAKEINTRESOURCE(1)) 取到应用图标。
//! 不依赖 rc.exe / 第三方 crate：直接按 PE 资源格式（.res）写出 RT_ICON 与 RT_GROUP_ICON。

use std::env;
use std::fs;
use std::path::PathBuf;

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const ICON_GROUP_ID: u32 = 1;
const LANG_EN_US: u16 = 0x0409;
/// .res 里整数 ID 的编码方式：低 16 位 0xFFFF 表示序号资源，高 16 位为序号（与 rc.exe 输出一致）。
const fn ordinal(id: u32) -> u32 {
    (id << 16) | 0xFFFF
}

fn u16_at(bytes: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(off)?, *bytes.get(off + 1)?]))
}

fn u32_at(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *bytes.get(off)?,
        *bytes.get(off + 1)?,
        *bytes.get(off + 2)?,
        *bytes.get(off + 3)?,
    ]))
}

fn push_entry(res: &mut Vec<u8>, type_id: u32, name_id: u32, data: &[u8]) {
    let header_size = 32u32;
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&header_size.to_le_bytes());
    res.extend_from_slice(&ordinal(type_id).to_le_bytes());
    res.extend_from_slice(&ordinal(name_id).to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&0x1010u16.to_le_bytes()); // MemoryFlags（与 rc.exe 默认一致）
    res.extend_from_slice(&LANG_EN_US.to_le_bytes()); // LanguageId
    res.extend_from_slice(&0u32.to_le_bytes()); // Version
    res.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}

fn build_icon_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    if ico.len() < 6 || u16_at(ico, 2) != Some(1) {
        return Err("不是合法的 ICO 文件".to_string());
    }
    let count = u16_at(ico, 4).ok_or("ICO 头不完整")? as usize;
    let mut res = Vec::new();
    // .res 空资源头（32 字节）：DataSize=0, HeaderSize=32, Type/Name 序号标记 0xFFFF
    res.extend_from_slice(&[0u8; 4]);
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&ordinal(0).to_le_bytes());
    res.extend_from_slice(&ordinal(0).to_le_bytes());
    res.extend_from_slice(&[0u8; 16]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes()); // reserved
    group.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for i in 0..count {
        let base = 6 + i * 16;
        let entry = ico.get(base..base + 16).ok_or("ICO 目录越界")?;
        let bytes = u32_at(entry, 8).ok_or("ICO 条目损坏")? as usize;
        let offset = u32_at(entry, 12).ok_or("ICO 条目损坏")? as usize;
        let image = ico
            .get(offset..offset + bytes)
            .ok_or("ICO 图像数据越界")?;
        let icon_id = (i as u32) + 1;
        push_entry(&mut res, RT_ICON, icon_id, image);
        group.extend_from_slice(&entry[0..8]); // width/height/color/reserved/planes/bitcount
        group.extend_from_slice(&(bytes as u32).to_le_bytes());
        group.extend_from_slice(&(icon_id as u16).to_le_bytes());
    }
    push_entry(&mut res, RT_GROUP_ICON, ICON_GROUP_ID, &group);
    Ok(res)
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let ico_path = manifest.join("../../../assets/MonitorBrightness.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    let ico = fs::read(&ico_path).expect("读取 assets/MonitorBrightness.ico 失败");
    let res = build_icon_res(&ico).expect("解析 ICO 失败");
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let res_path = out_dir.join("app_icon.res");
    fs::write(&res_path, &res).expect("写入 app_icon.res 失败");
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
