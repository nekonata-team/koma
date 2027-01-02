use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use crate::Res;

const ICO_SIZES: [u32; 6] = [16, 32, 48, 64, 128, 256];

/// Generates a multi-size PNG-encoded Windows `.ico` from a square source PNG.
pub fn build_ico(src: &Path, dst: &Path) -> Res {
    if !src.is_file() {
        return Err(format!("Missing icon PNG: {}", src.display()).into());
    }
    let image = ico::IconImage::read_png(BufReader::new(File::open(src)?))?;
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 || width != height {
        return Err(format!("Expected square icon PNG, got {width}x{height}").into());
    }

    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for size in ICO_SIZES {
        let resized = downsample_rgba(image.rgba_data(), width, size);
        let entry_img = ico::IconImage::from_rgba_data(size, size, resized);
        dir.add_entry(ico::IconDirEntry::encode_as_png(&entry_img)?);
    }

    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = File::create(dst)?;
    dir.write(&mut out)?;
    Ok(())
}

fn downsample_rgba(src: &[u8], src_size: u32, dst_size: u32) -> Vec<u8> {
    if src_size == dst_size {
        return src.to_vec();
    }
    let src_u = src_size as usize;
    let dst_u = dst_size as usize;
    let mut out = vec![0_u8; dst_u * dst_u * 4];
    for dy in 0..dst_u {
        let y0 = dy * src_u / dst_u;
        let y1 = ((dy + 1) * src_u / dst_u).max(y0 + 1).min(src_u);
        for dx in 0..dst_u {
            let x0 = dx * src_u / dst_u;
            let x1 = ((dx + 1) * src_u / dst_u).max(x0 + 1).min(src_u);
            let mut sum = [0_u64; 4];
            let mut count = 0_u64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let idx = (sy * src_u + sx) * 4;
                    for c in 0..4 {
                        sum[c] += u64::from(src[idx + c]);
                    }
                    count += 1;
                }
            }
            let out_idx = (dy * dst_u + dx) * 4;
            for c in 0..4 {
                out[out_idx + c] = ((sum[c] + count / 2) / count) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn builds_valid_multi_size_ico_from_app_icon() -> Res {
        let icon = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/koma-app/resources/icon_1024.png");
        let tmp = std::env::temp_dir().join(format!("koma-xtask-ico-{}.ico", std::process::id()));
        build_ico(&icon, &tmp)?;
        let dir = ico::IconDir::read(BufReader::new(File::open(&tmp)?))?;
        let _ = fs::remove_file(&tmp);

        let sizes: Vec<u32> = dir.entries().iter().map(ico::IconDirEntry::width).collect();
        assert_eq!(sizes, ICO_SIZES);
        for entry in dir.entries() {
            assert!(entry.is_png());
            let decoded = entry.decode()?;
            assert_eq!(decoded.width(), entry.width());
            assert_eq!(decoded.height(), entry.height());
        }
        Ok(())
    }
}
