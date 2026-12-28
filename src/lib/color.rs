use gpui_kit::{Hsla, Rgba};
use image::RgbaImage;
use image::imageops::{self, FilterType};

const SAMPLE_SIZE: u32 = 32;
const MIN_ALPHA: u8 = 128;
const MIN_LIGHTNESS: f32 = 0.08;
const MAX_LIGHTNESS: f32 = 0.92;
const MIN_SATURATION: f32 = 0.15;
const HUE_BUCKET_COUNT: usize = 12;
const HUE_BUCKET_WIDTH: f32 = 1.0 / 12.0;

#[derive(Debug, Default, Clone, Copy)]
struct HueBucket {
    count: u64,
    red: u64,
    green: u64,
    blue: u64,
}

pub fn main_color(image: &RgbaImage) -> Option<Hsla> {
    main_color_rgb(image).map(rgb_to_hsla)
}

pub fn main_color_rgb(image: &RgbaImage) -> Option<[u8; 3]> {
    let resized = imageops::resize(image, SAMPLE_SIZE, SAMPLE_SIZE, FilterType::Triangle);
    let mut buckets = [HueBucket::default(); HUE_BUCKET_COUNT];
    for pixel in resized.pixels() {
        if pixel[3] < MIN_ALPHA {
            continue;
        }
        let hsla = Hsla::from(Rgba {
            r: f32::from(pixel[0]) / 255.0,
            g: f32::from(pixel[1]) / 255.0,
            b: f32::from(pixel[2]) / 255.0,
            a: f32::from(pixel[3]) / 255.0,
        });
        if hsla.l <= MIN_LIGHTNESS || hsla.l >= MAX_LIGHTNESS || hsla.s <= MIN_SATURATION {
            continue;
        }
        let bucket_index = hue_bucket(hsla.h);
        let bucket = &mut buckets[bucket_index];
        bucket.count += 1;
        bucket.red += u64::from(pixel[0]);
        bucket.green += u64::from(pixel[1]);
        bucket.blue += u64::from(pixel[2]);
    }
    let best = buckets.iter().max_by_key(|bucket| bucket.count)?;
    if best.count == 0 {
        return None;
    }
    let red = u8::try_from(best.red / best.count).ok()?;
    let green = u8::try_from(best.green / best.count).ok()?;
    let blue = u8::try_from(best.blue / best.count).ok()?;
    Some([red, green, blue])
}

fn hue_bucket(hue: f32) -> usize {
    let mut upper_bound = HUE_BUCKET_WIDTH;
    for index in 0..HUE_BUCKET_COUNT - 1 {
        if hue < upper_bound {
            return index;
        }
        upper_bound += HUE_BUCKET_WIDTH;
    }
    HUE_BUCKET_COUNT - 1
}

pub fn rgb_to_hsla(rgb: [u8; 3]) -> Hsla {
    Hsla::from(Rgba {
        r: f32::from(rgb[0]) / 255.0,
        g: f32::from(rgb[1]) / 255.0,
        b: f32::from(rgb[2]) / 255.0,
        a: 1.0,
    })
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    fn solid(width: u32, height: u32, color: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(width, height, color)
    }

    #[test]
    fn solid_red_icon_returns_red() {
        let image = solid(64, 64, Rgba([255, 0, 0, 255]));
        let color = main_color(&image);
        let Some(color) = color else {
            panic!("red icon produced no main color");
        };
        assert!(color.h < 0.02 || color.h > 0.98);
        assert!((color.s - 1.0).abs() < 0.01);
        assert!((color.l - 0.5).abs() < 0.02);
        assert!((color.a - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn solid_blue_icon_returns_blue() {
        let image = solid(64, 64, Rgba([0, 0, 255, 255]));
        let color = main_color(&image);
        let Some(color) = color else {
            panic!("blue icon produced no main color");
        };
        assert!((color.h - (240.0 / 360.0)).abs() < 0.02);
        assert!((color.s - 1.0).abs() < 0.01);
    }

    #[test]
    fn transparent_icon_returns_none() {
        let image = solid(32, 32, Rgba([255, 0, 0, 0]));
        assert_eq!(main_color(&image), None);
    }

    #[test]
    fn mostly_transparent_icon_returns_none() {
        let mut image = solid(64, 64, Rgba([255, 0, 0, 0]));
        image.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        assert_eq!(main_color(&image), None);
    }

    #[test]
    fn semi_transparent_icon_returns_none() {
        let image = solid(32, 32, Rgba([255, 0, 0, 127]));
        assert_eq!(main_color(&image), None);
    }

    #[test]
    fn gray_black_and_white_icon_returns_none() {
        let mut image = solid(32, 32, Rgba([128, 128, 128, 255]));
        for pixel in image.pixels_mut().step_by(3) {
            *pixel = Rgba([0, 0, 0, 255]);
        }
        for pixel in image.pixels_mut().skip(1).step_by(3) {
            *pixel = Rgba([255, 255, 255, 255]);
        }
        assert_eq!(main_color(&image), None);
    }

    #[test]
    fn near_white_and_near_black_colored_pixels_are_skipped() {
        let mut image = solid(32, 32, Rgba([250, 248, 252, 255]));
        for pixel in image.pixels_mut().step_by(2) {
            *pixel = Rgba([6, 2, 8, 255]);
        }
        assert_eq!(main_color(&image), None);
    }

    #[test]
    fn mixed_icon_picks_dominant_hue_average() {
        let mut image = solid(32, 32, Rgba([0, 0, 255, 255]));
        let shades = [[200, 0, 0], [255, 0, 0], [160, 0, 0]];
        for y in 0..32 {
            for x in 0..32 {
                if x < 18 {
                    let shade = shades[(x as usize) % shades.len()];
                    image.put_pixel(x, y, Rgba([shade[0], shade[1], shade[2], 255]));
                }
            }
        }
        let rgb = main_color_rgb(&image);
        assert_eq!(rgb, Some([205, 0, 0]));
        let color = main_color(&image);
        let Some(color) = color else {
            panic!("mixed icon produced no main color");
        };
        assert!(color.h < 0.02 || color.h > 0.98);
    }

    #[test]
    fn rgb_to_hsla_preserves_primary_colors() {
        let red = rgb_to_hsla([255, 0, 0]);
        let blue = rgb_to_hsla([0, 0, 255]);
        assert!(red.h < 0.02 || red.h > 0.98);
        assert!((blue.h - (240.0 / 360.0)).abs() < 0.02);
        assert!((red.l - 0.5).abs() < 0.01);
        assert!((red.a - 1.0).abs() < f32::EPSILON);
    }
}
