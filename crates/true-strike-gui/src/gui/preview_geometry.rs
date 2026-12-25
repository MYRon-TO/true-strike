//! Pure preview and normalized ROI geometry.

use iced::{Point, Rectangle, Size};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizedRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn image_bounds(control: Rectangle, image: Size<u32>) -> Option<Rectangle> {
    if control.width <= 0.0 || control.height <= 0.0 || image.width == 0 || image.height == 0 {
        return None;
    }
    let scale = (control.width / image.width as f32).min(control.height / image.height as f32);
    let width = image.width as f32 * scale;
    let height = image.height as f32 * scale;
    Some(Rectangle {
        x: control.x + (control.width - width) / 2.0,
        y: control.y + (control.height - height) / 2.0,
        width,
        height,
    })
}

/// Drawing and pointer conversion must use the same press-time transform,
/// even when a refresh reflows the title or moves a panel divider.
pub fn canvas_bounds(
    control: Rectangle,
    image: Size<u32>,
    pressed: Option<Rectangle>,
) -> Option<Rectangle> {
    pressed.or_else(|| image_bounds(control, image))
}

pub fn normalized_to_display(roi: NormalizedRect, image: Rectangle) -> Rectangle {
    Rectangle {
        x: image.x + image.width * roi.x as f32,
        y: image.y + image.height * roi.y as f32,
        width: image.width * roi.width as f32,
        height: image.height * roi.height as f32,
    }
}

/// Maps one fixed-frame pixel position into the aspect-fitted image rectangle.
pub fn frame_pixel_to_display(point: (f64, f64), frame: Size<u32>, image: Rectangle) -> Point {
    Point::new(
        image.x + image.width * (point.0 / f64::from(frame.width)) as f32,
        image.y + image.height * (point.1 / f64::from(frame.height)) as f32,
    )
}

pub fn frame_pixel_rect_to_display(
    rect: (f64, f64, f64, f64),
    frame: Size<u32>,
    image: Rectangle,
) -> Rectangle {
    let origin = frame_pixel_to_display((rect.0, rect.1), frame, image);
    Rectangle::new(
        origin,
        Size::new(
            image.width * (rect.2 / f64::from(frame.width)) as f32,
            image.height * (rect.3 / f64::from(frame.height)) as f32,
        ),
    )
}

pub fn display_to_normalized(point: Point, image: Rectangle) -> Option<Point> {
    if image.width <= 0.0
        || image.height <= 0.0
        || point.x < image.x
        || point.y < image.y
        || point.x > image.x + image.width
        || point.y > image.y + image.height
    {
        return None;
    }
    Some(clamp_to_normalized(point, image))
}

pub fn clamp_to_normalized(point: Point, image: Rectangle) -> Point {
    Point::new(
        ((point.x - image.x) / image.width).clamp(0.0, 1.0),
        ((point.y - image.y) / image.height).clamp(0.0, 1.0),
    )
}

pub fn drag_rect(start: Point, current: Point) -> Option<NormalizedRect> {
    let left = f64::from(start.x.min(current.x)).clamp(0.0, 1.0);
    let top = f64::from(start.y.min(current.y)).clamp(0.0, 1.0);
    let right = f64::from(start.x.max(current.x)).clamp(0.0, 1.0);
    let bottom = f64::from(start.y.max(current.y)).clamp(0.0, 1.0);
    let width = right - left;
    let height = bottom - top;
    (width > 0.0 && height > 0.0).then_some(NormalizedRect {
        x: left,
        y: top,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::ORIGIN, Size::new(width, height))
    }

    #[test]
    fn aspect_fit_handles_equal_horizontal_and_vertical_letterboxing() {
        assert_eq!(
            image_bounds(rect(800.0, 600.0), Size::new(4, 3)),
            Some(rect(800.0, 600.0))
        );
        assert_eq!(
            image_bounds(rect(1000.0, 600.0), Size::new(4, 3)),
            Some(Rectangle::new(
                Point::new(100.0, 0.0),
                Size::new(800.0, 600.0)
            ))
        );
        assert_eq!(
            image_bounds(rect(800.0, 600.0), Size::new(16, 9)),
            Some(Rectangle::new(
                Point::new(0.0, 75.0),
                Size::new(800.0, 450.0)
            ))
        );
    }

    #[test]
    fn dragging_keeps_the_press_transform_across_panel_reflow() {
        let size = Size::new(4, 3);
        let pressed = canvas_bounds(rect(1000.0, 600.0), size, None).unwrap();
        let moved = Rectangle::new(Point::new(20.0, 80.0), Size::new(400.0, 400.0));
        let locked = canvas_bounds(moved, size, Some(pressed)).unwrap();
        assert_eq!(locked, pressed);
        assert_eq!(
            clamp_to_normalized(Point::new(500.0, 300.0), locked),
            Point::new(0.5, 0.5)
        );
        assert_ne!(canvas_bounds(moved, size, None), Some(pressed));
    }

    #[test]
    fn fixed_frame_pixels_map_into_letterboxed_display() {
        let control = Rectangle::new(Point::new(10.0, 20.0), Size::new(1000.0, 600.0));
        let image = image_bounds(control, Size::new(400, 300)).unwrap();
        assert_eq!(
            image,
            Rectangle::new(Point::new(110.0, 20.0), Size::new(800.0, 600.0))
        );
        assert_eq!(
            frame_pixel_to_display((200.0, 150.0), Size::new(400, 300), image),
            Point::new(510.0, 320.0)
        );
        assert_eq!(
            frame_pixel_rect_to_display((100.0, 75.0, 200.0, 150.0), Size::new(400, 300), image),
            Rectangle::new(Point::new(310.0, 170.0), Size::new(400.0, 300.0))
        );
    }

    #[test]
    fn all_drag_directions_sort_to_the_same_positive_rectangle() {
        for (a, b) in [
            (Point::new(0.2, 0.3), Point::new(0.7, 0.8)),
            (Point::new(0.7, 0.3), Point::new(0.2, 0.8)),
            (Point::new(0.2, 0.8), Point::new(0.7, 0.3)),
            (Point::new(0.7, 0.8), Point::new(0.2, 0.3)),
        ] {
            let actual = drag_rect(a, b).unwrap();
            assert!((actual.x - 0.2).abs() < 1e-6);
            assert!((actual.y - 0.3).abs() < 1e-6);
            assert!((actual.width - 0.5).abs() < 1e-6);
            assert!((actual.height - 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn edges_corners_clamping_and_zero_area_are_deterministic() {
        let image = Rectangle::new(Point::new(10.0, 20.0), Size::new(100.0, 50.0));
        assert_eq!(
            display_to_normalized(Point::new(10.0, 20.0), image),
            Some(Point::ORIGIN)
        );
        assert_eq!(
            display_to_normalized(Point::new(110.0, 70.0), image),
            Some(Point::new(1.0, 1.0))
        );
        assert_eq!(
            clamp_to_normalized(Point::new(-5.0, 90.0), image),
            Point::new(0.0, 1.0)
        );
        assert_eq!(drag_rect(Point::new(0.2, 0.2), Point::new(0.2, 0.8)), None);
        assert_eq!(drag_rect(Point::new(0.2, 0.2), Point::new(0.8, 0.2)), None);
    }

    #[test]
    fn normalized_display_round_trip_and_bottom_right_stay_bounded() {
        let image = Rectangle::new(Point::new(13.0, 17.0), Size::new(777.0, 333.0));
        let roi = NormalizedRect {
            x: 0.123,
            y: 0.234,
            width: 0.877,
            height: 0.766,
        };
        let display = normalized_to_display(roi, image);
        let start = display_to_normalized(Point::new(display.x, display.y), image).unwrap();
        let end = display_to_normalized(
            Point::new(display.x + display.width, display.y + display.height),
            image,
        )
        .unwrap();
        let round_trip = drag_rect(start, end).unwrap();
        assert!((round_trip.x - roi.x).abs() < 1e-6);
        assert!((round_trip.y - roi.y).abs() < 1e-6);
        assert!(round_trip.x + round_trip.width <= 1.0);
        assert!(round_trip.y + round_trip.height <= 1.0);
    }
}
