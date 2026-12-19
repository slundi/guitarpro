//! Glyph outlines in staff spaces.

use skrifa::PathSink;

/// A point in staff spaces, y up.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }
}

/// A box from its bottom-left (south-west) to its top-right (north-east)
/// corner, in staff spaces.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BBox {
    pub south_west: Point,
    pub north_east: Point,
}

impl BBox {
    pub fn width(&self) -> f32 {
        self.north_east.x - self.south_west.x
    }

    pub fn height(&self) -> f32 {
        self.north_east.y - self.south_west.y
    }

    fn around(point: Point) -> BBox {
        BBox {
            south_west: point,
            north_east: point,
        }
    }

    fn include(&mut self, point: Point) {
        self.south_west.x = self.south_west.x.min(point.x);
        self.south_west.y = self.south_west.y.min(point.y);
        self.north_east.x = self.north_east.x.max(point.x);
        self.north_east.y = self.north_east.y.max(point.y);
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PathCommand {
    MoveTo(Point),
    LineTo(Point),
    QuadTo {
        control: Point,
        to: Point,
    },
    CurveTo {
        control1: Point,
        control2: Point,
        to: Point,
    },
    Close,
}

/// A glyph outline: subpaths of lines and Bézier curves, in staff spaces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    commands: Vec<PathCommand>,
}

/// Points taken on each curve by [`Path::bounds`].
const CURVE_SAMPLES: u16 = 16;

impl Path {
    pub fn commands(&self) -> &[PathCommand] {
        &self.commands
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn push(&mut self, command: PathCommand) {
        self.commands.push(command);
    }

    /// Moves every point by (`dx`, `dy`).
    pub fn translate(&mut self, dx: f32, dy: f32) {
        let shift = |point: &mut Point| {
            point.x += dx;
            point.y += dy;
        };
        for command in &mut self.commands {
            match command {
                PathCommand::MoveTo(to) | PathCommand::LineTo(to) => shift(to),
                PathCommand::QuadTo { control, to } => {
                    shift(control);
                    shift(to);
                }
                PathCommand::CurveTo {
                    control1,
                    control2,
                    to,
                } => {
                    shift(control1);
                    shift(control2);
                    shift(to);
                }
                PathCommand::Close => {}
            }
        }
    }

    /// The box around the drawn shape (curves sampled, not their control
    /// points), or `None` for an empty path.
    pub fn bounds(&self) -> Option<BBox> {
        let mut bounds: Option<BBox> = None;
        let mut include = |point: Point| match bounds.as_mut() {
            Some(found) => found.include(point),
            None => bounds = Some(BBox::around(point)),
        };
        let mut current = Point::default();
        let mut subpath_start = Point::default();
        for command in &self.commands {
            match *command {
                PathCommand::MoveTo(to) => {
                    subpath_start = to;
                    current = to;
                    include(to);
                }
                PathCommand::LineTo(to) => {
                    current = to;
                    include(to);
                }
                PathCommand::QuadTo { control, to } => {
                    for step in 1..=CURVE_SAMPLES {
                        let time = f32::from(step) / f32::from(CURVE_SAMPLES);
                        include(quad_at(current, control, to, time));
                    }
                    current = to;
                }
                PathCommand::CurveTo {
                    control1,
                    control2,
                    to,
                } => {
                    for step in 1..=CURVE_SAMPLES {
                        let time = f32::from(step) / f32::from(CURVE_SAMPLES);
                        include(cubic_at(current, control1, control2, to, time));
                    }
                    current = to;
                }
                PathCommand::Close => current = subpath_start,
            }
        }
        bounds
    }
}

fn quad_at(start: Point, control: Point, end: Point, time: f32) -> Point {
    let rest = 1.0 - time;
    let blend = |from: f32, via: f32, to: f32| {
        rest * rest * from + 2.0 * rest * time * via + time * time * to
    };
    Point::new(
        blend(start.x, control.x, end.x),
        blend(start.y, control.y, end.y),
    )
}

fn cubic_at(start: Point, control1: Point, control2: Point, end: Point, time: f32) -> Point {
    let rest = 1.0 - time;
    let blend = |from: f32, via1: f32, via2: f32, to: f32| {
        rest * rest * rest * from
            + 3.0 * rest * rest * time * via1
            + 3.0 * rest * time * time * via2
            + time * time * time * to
    };
    Point::new(
        blend(start.x, control1.x, control2.x, end.x),
        blend(start.y, control1.y, control2.y, end.y),
    )
}

/// Collects a drawn outline, scaling font units to staff spaces.
pub(super) struct StaffSpaceSink {
    pub(super) scale: f32,
    pub(super) path: Path,
}

impl StaffSpaceSink {
    fn point(&self, x: f32, y: f32) -> Point {
        Point::new(x * self.scale, y * self.scale)
    }
}

impl PathSink for StaffSpaceSink {
    fn move_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.path.push(PathCommand::MoveTo(to));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.point(x, y);
        self.path.push(PathCommand::LineTo(to));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let command = PathCommand::QuadTo {
            control: self.point(cx0, cy0),
            to: self.point(x, y),
        };
        self.path.push(command);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let command = PathCommand::CurveTo {
            control1: self.point(cx0, cy0),
            control2: self.point(cx1, cy1),
            to: self.point(x, y),
        };
        self.path.push(command);
    }

    fn close(&mut self) {
        self.path.push(PathCommand::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close_to(left: f32, right: f32) -> bool {
        (left - right).abs() < 1e-4
    }

    #[test]
    fn empty_path_has_no_bounds() {
        assert_eq!(Path::default().bounds(), None);
        assert!(Path::default().is_empty());
    }

    #[test]
    fn line_bounds() {
        let mut path = Path::default();
        path.push(PathCommand::MoveTo(Point::new(1.0, -2.0)));
        path.push(PathCommand::LineTo(Point::new(-1.0, 3.0)));
        path.push(PathCommand::Close);
        let bounds = path.bounds();
        assert_eq!(
            bounds,
            Some(BBox {
                south_west: Point::new(-1.0, -2.0),
                north_east: Point::new(1.0, 3.0),
            })
        );
        let size = bounds.unwrap_or_default();
        assert!(close_to(size.width(), 2.0) && close_to(size.height(), 5.0));
    }

    #[test]
    fn curve_bounds_follow_the_curve_not_the_control_points() {
        // A cubic arch from (0,0) to (2,0) with control points at height 4
        // peaks at 3 (t = 0.5): the box must not reach 4.
        let mut path = Path::default();
        path.push(PathCommand::MoveTo(Point::new(0.0, 0.0)));
        path.push(PathCommand::CurveTo {
            control1: Point::new(0.0, 4.0),
            control2: Point::new(2.0, 4.0),
            to: Point::new(2.0, 0.0),
        });
        // A quad arch from (2,0) back to (0,0) through a control at -2
        // dips to -1.
        path.push(PathCommand::QuadTo {
            control: Point::new(1.0, -2.0),
            to: Point::new(0.0, 0.0),
        });
        let bounds = path.bounds().unwrap_or_default();
        assert!(close_to(bounds.north_east.y, 3.0), "{bounds:?}");
        assert!(close_to(bounds.south_west.y, -1.0), "{bounds:?}");
        assert!(close_to(bounds.width(), 2.0), "{bounds:?}");
    }

    #[test]
    fn close_returns_to_the_subpath_start() {
        let mut path = Path::default();
        path.push(PathCommand::MoveTo(Point::new(0.0, 0.0)));
        path.push(PathCommand::LineTo(Point::new(1.0, 0.0)));
        path.push(PathCommand::Close);
        // Drawn from (0,0) after the close, the curve stays in x 0..0.5.
        path.push(PathCommand::QuadTo {
            control: Point::new(0.5, 0.0),
            to: Point::new(0.5, 0.0),
        });
        let bounds = path.bounds().unwrap_or_default();
        assert!(close_to(bounds.north_east.x, 1.0) && close_to(bounds.south_west.x, 0.0));
    }

    #[test]
    fn sink_scales_to_staff_spaces() {
        let mut sink = StaffSpaceSink {
            scale: 0.004,
            path: Path::default(),
        };
        sink.move_to(250.0, 0.0);
        sink.line_to(500.0, 250.0);
        sink.quad_to(0.0, 0.0, 250.0, 250.0);
        sink.curve_to(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        sink.close();
        let commands = sink.path.commands();
        assert_eq!(commands.len(), 5);
        assert_eq!(commands[0], PathCommand::MoveTo(Point::new(1.0, 0.0)));
        assert_eq!(commands[1], PathCommand::LineTo(Point::new(2.0, 1.0)));
        assert_eq!(commands[4], PathCommand::Close);
    }
}
