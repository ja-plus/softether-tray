#[cfg(any(
    windows,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
))]
#[test]
fn an_icon_made_smaller_averages_by_alpha_and_keeps_its_shape() {
    use cpui::Bitmap;

    use super::image::scaled;

    // Half red, half clear: one pixel of it is red at half strength, not a darker red.
    let rgba = [[255, 0, 0, 255], [0, 0, 255, 0]].repeat(2).concat();
    let half = Bitmap::from_rgba(2, 2, rgba).unwrap();
    assert_eq!(scaled(&half, 1), [255, 0, 0, 128]);
    // A wide icon is centered in the square, with clear rows above and below.
    let wide = Bitmap::from_rgba(2, 1, [255_u8; 8].to_vec()).unwrap();
    let square = scaled(&wide, 4);
    let alpha: Vec<u8> = square.as_chunks::<4>().0.iter().map(|pixel| pixel[3]).collect();
    assert_eq!(
        alpha,
        [
            0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0
        ]
    );
}
