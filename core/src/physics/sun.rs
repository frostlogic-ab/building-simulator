//! Where the sun stands, and the heat that it sends through the windows.
//!
//! A window gets the sun itself, light from the sky and light from the ground. How
//! much depends on the direction that it faces and on its [`Shading`].
//!
//! Left out: the refraction of the air, which lifts the sun by 0.1° when it stands 7°
//! high, shadows of other buildings and of the building itself, what an overhang
//! takes of the light from the sky, and the sun that warms outside walls and frames.

use chrono::{NaiveDate, NaiveDateTime, Timelike};

use crate::model::Location;
use crate::model::construction::WindowType;
use crate::model::room::{Shading, Window};
use crate::physics::weather::Weather;

/// The sun outside the atmosphere at its mean distance, in W/m².
const SOLAR_CONSTANT: f64 = 1361.0;
/// The share of the light that the ground sends back. Common for grass and asphalt;
/// snow sends back more.
const GROUND: f64 = 0.2;
/// Light from the sky and the ground comes from everywhere. Glass lets as much of it
/// through as of light at this angle, in degrees.
const DIFFUSE_ANGLE: f64 = 60.0;
/// The category of the glass in the formula of Karlsson and Roos: 4 is for common
/// glass with thin coatings.
const GLASS_CATEGORY: f64 = 4.0;

/// Where the sun stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    /// Above the horizon, in degrees. Below zero at night.
    pub height: f64,
    /// The compass direction towards the sun, in degrees: 90 is east and 180 south.
    pub direction: f64,
}

impl Position {
    /// At `time` on the clocks of the building, which never have summer time.
    ///
    /// With the equations of the NOAA solar calculator, which follow Jean Meeus,
    /// "Astronomical Algorithms". They are right within 0.01° from 1900 to 2100.
    pub fn at(location: &Location, time: NaiveDateTime) -> Self {
        let sin = |degrees: f64| degrees.to_radians().sin();
        let cos = |degrees: f64| degrees.to_radians().cos();
        let orbit = Orbit::at(centuries(location, time));
        let minute = f64::from(time.num_seconds_from_midnight()) / 60.0
            + f64::from(time.nanosecond()) / 60e9;
        // The time on a sundial, in minutes.
        let solar = minute + orbit.sundial_ahead + 4.0 * location.longitude_deg
            - 60.0 * location.utc_offset_h;
        let hour_angle = solar / 4.0 - 180.0;
        let (latitude, declination) = (location.latitude_deg, orbit.declination);

        let up =
            sin(latitude) * sin(declination) + cos(latitude) * cos(declination) * cos(hour_angle);
        let east = -cos(declination) * sin(hour_angle);
        let north =
            cos(latitude) * sin(declination) - sin(latitude) * cos(declination) * cos(hour_angle);
        Self {
            height: up.clamp(-1.0, 1.0).asin().to_degrees(),
            direction: east.atan2(north).to_degrees().rem_euclid(360.0),
        }
    }
}

/// The way of the earth around the sun, at one time.
struct Orbit {
    /// How far north of the equator the sun stands, in degrees.
    declination: f64,
    /// How far a sundial is ahead of a clock, in minutes.
    sundial_ahead: f64,
    /// To the sun, compared with the mean.
    distance: f64,
}

/// Since noon on 2000-01-01 in UTC.
fn centuries(location: &Location, time: NaiveDateTime) -> f64 {
    let day = NaiveDate::from_ymd_opt(2000, 1, 1).expect("a date");
    let first = day.and_hms_opt(12, 0, 0).expect("a time");
    let seconds = (time - first).num_seconds() as f64 - 3600.0 * location.utc_offset_h;
    seconds / 86_400.0 / 36_525.0
}

impl Orbit {
    fn at(centuries: f64) -> Self {
        let t = centuries;
        let sin = |degrees: f64| degrees.to_radians().sin();
        let cos = |degrees: f64| degrees.to_radians().cos();
        let mean_longitude = 280.46646 + t * (36_000.769_83 + t * 0.000_303_2);
        let anomaly = 357.52911 + t * (35_999.050_29 - t * 0.000_153_7);
        let eccentricity = 0.016_708_634 - t * 0.000_042_037;
        let center = (1.914_602 - t * 0.004_817) * sin(anomaly)
            + 0.019_993 * sin(2.0 * anomaly)
            + 0.000_289 * sin(3.0 * anomaly);
        let node = 125.04 - 1934.136 * t;
        let longitude = mean_longitude + center - 0.00569 - 0.00478 * sin(node);
        let tilt = 23.439_291 - 0.013_004_2 * t + 0.00256 * cos(node);

        let y = (tilt / 2.0).to_radians().tan().powi(2);
        let ahead = y * sin(2.0 * mean_longitude) - 2.0 * eccentricity * sin(anomaly)
            + 4.0 * eccentricity * y * sin(anomaly) * cos(2.0 * mean_longitude)
            - 0.5 * y * y * sin(4.0 * mean_longitude)
            - 1.25 * eccentricity * eccentricity * sin(2.0 * anomaly);
        Self {
            declination: (sin(tilt) * sin(longitude)).asin().to_degrees(),
            sundial_ahead: 4.0 * ahead.to_degrees(),
            distance: (1.0 - eccentricity * eccentricity)
                / (1.0 + eccentricity * cos(anomaly + center)),
        }
    }
}

/// The sun and the sky at one time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sunshine {
    pub position: Position,
    /// From the sun itself on a surface that faces it, in W/m².
    pub direct: f64,
    /// From the sky on level ground, in W/m².
    pub diffuse: f64,
}

impl Sunshine {
    /// Neither sun nor daylight.
    pub const NONE: Self = Self {
        position: Position {
            height: -90.0,
            direction: 0.0,
        },
        direct: 0.0,
        diffuse: 0.0,
    };

    /// What `weather` sends to `location`.
    pub fn of(location: &Location, weather: &Weather) -> Self {
        Self {
            position: Position::at(location, weather.time),
            direct: weather.direct_sun,
            diffuse: weather.diffuse_sun,
        }
    }

    /// Without a cloud. With the weakening of the sun from Meinel and Meinel
    /// ("Applied Solar Energy", 1976), the way through the air from Kasten and Young
    /// (1989), and the light from the sky from Liu and Jordan (1960).
    pub fn clear(location: &Location, time: NaiveDateTime) -> Self {
        let position = Position::at(location, time);
        let height = position.height;
        if height <= 0.0 {
            return Self {
                position,
                ..Self::NONE
            };
        }
        let distance = Orbit::at(centuries(location, time)).distance;
        let outside = SOLAR_CONSTANT / (distance * distance);
        let up = height.to_radians().sin();
        // How much air the light passes, compared with a sun right above.
        let air = 1.0 / (up + 0.50572 * (height + 6.07995).powf(-1.6364));
        let passes = 0.7_f64.powf(air.powf(0.678));
        Self {
            position,
            direct: outside * passes,
            diffuse: outside * up * (0.271 - 0.294 * passes),
        }
    }

    /// On level ground, in W/m².
    pub fn on_the_ground(&self) -> f64 {
        self.direct * self.position.height.max(0.0).to_radians().sin() + self.diffuse
    }
}

/// The glass of one window, as the sun sees it.
#[derive(Clone, Debug)]
pub struct SunWindow {
    faces: Direction,
    /// Of the glass, in m².
    area: f64,
    /// Of the whole window, in m.
    height: f64,
    panes: f64,
    g_value: f64,
    /// m
    overhang: f64,
    lets_through: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Direction {
    Up,
    Down,
    /// Of a wall, in degrees as in [`Position::direction`].
    Compass(f64),
}

impl SunWindow {
    /// `side` is the name of the side of the room that the window is in. Without a
    /// g-value, the window lets nothing through.
    pub fn new(side: &str, window: &Window, window_type: &WindowType) -> Self {
        let shading = window.shading.as_ref();
        let glass = 1.0 - window_type.frame.area_share;
        Self {
            faces: match side {
                "ceiling" => Direction::Up,
                "floor" => Direction::Down,
                "north" => Direction::Compass(0.0),
                "east" => Direction::Compass(90.0),
                "south" => Direction::Compass(180.0),
                "west" => Direction::Compass(270.0),
                _ => panic!("a room has no side \"{side}\""),
            },
            area: window.width_m * window.height_m * glass,
            height: window.height_m,
            panes: window_type.panes.len() as f64,
            g_value: window_type.g_value.unwrap_or(0.0),
            overhang: shading.map_or(0.0, |it: &Shading| it.overhang_m),
            lets_through: shading.map_or(1.0, |it| it.lets_through),
        }
    }

    /// The heat that gets into the room, in W.
    pub fn heat(&self, sunshine: &Sunshine) -> f64 {
        let Sunshine {
            position,
            direct,
            diffuse,
        } = *sunshine;
        let height = position.height.to_radians();
        // The cosine of the angle between the sun and straight at the window.
        let (straight, sunlit) = match self.faces {
            Direction::Up => (height.sin(), 1.0),
            Direction::Down => (0.0, 1.0),
            Direction::Compass(faces) => {
                let aside = (position.direction - faces).to_radians().cos();
                let straight = height.cos() * aside;
                (straight, self.sunlit(height.sin(), straight))
            }
        };
        let from_sun = if position.height > 0.0 && straight > 0.0 {
            let angle = straight.min(1.0).acos().to_degrees();
            direct * straight * sunlit * self.passes(angle)
        } else {
            0.0
        };
        let ground = GROUND * sunshine.on_the_ground();
        let around = match self.faces {
            Direction::Up => diffuse,
            Direction::Down => ground,
            Direction::Compass(_) => (diffuse + ground) / 2.0,
        };
        let from_around = around * self.passes(DIFFUSE_ANGLE);
        self.area * self.lets_through * (from_sun + from_around)
    }

    /// The share of the window below the shadow of the overhang, which gets longer
    /// the higher the sun stands. `up` and `straight` are the parts of the direction
    /// to the sun that go up and straight out from the wall.
    fn sunlit(&self, up: f64, straight: f64) -> f64 {
        if straight <= 0.0 {
            return 0.0;
        }
        let shadow = self.overhang * up.max(0.0) / straight;
        (1.0 - shadow / self.height).max(0.0)
    }

    /// The share of the heat that gets through the glass when the light comes at
    /// `angle`, in degrees from straight on.
    ///
    /// From Karlsson and Roos, "Modelling the angular behaviour of the total solar
    /// energy transmittance of windows", Solar Energy 69 (2000).
    fn passes(&self, angle: f64) -> f64 {
        let z = angle / 90.0;
        let (panes, category) = (self.panes, GLASS_CATEGORY);
        let (a, b) = (8.0, 0.25 / category);
        let c = 1.0 - a - b;
        let alpha = 5.2 + 0.7 * category;
        let gamma = (5.26 + 0.06 * panes) + (0.73 + 0.04 * panes) * category;
        let share = 1.0 - a * z.powf(alpha) - b * z * z - c * z.powf(gamma);
        self.g_value * share.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn south(overhang: f64) -> SunWindow {
        SunWindow {
            faces: Direction::Compass(180.0),
            area: 1.0,
            height: 1.6,
            panes: 3.0,
            g_value: 0.5,
            overhang,
            lets_through: 1.0,
        }
    }

    fn sun(height: f64, direction: f64) -> Sunshine {
        Sunshine {
            position: Position { height, direction },
            direct: 800.0,
            diffuse: 0.0,
        }
    }

    #[test]
    fn glass_lets_less_through_the_more_the_light_comes_from_the_side() {
        let window = south(0.0);
        assert!((window.passes(0.0) - 0.5).abs() < 1e-12);
        assert!(window.passes(90.0) < 1e-12);
        let shares: Vec<_> = (0..=9)
            .map(|it| window.passes(f64::from(it) * 10.0))
            .collect();
        assert!(shares.is_sorted_by(|a, b| a >= b), "{shares:?}");
        assert!(shares[4] > 0.47, "{shares:?}");
    }

    #[test]
    fn an_overhang_shades_from_a_high_sun_and_not_from_a_low_one() {
        // With the sun as far up as out, the shadow is as long as the overhang: half of the window.
        assert!((south(0.8).sunlit(1.0, 1.0) - 0.5).abs() < 1e-12);
        let left =
            |height| south(0.8).heat(&sun(height, 180.0)) / south(0.0).heat(&sun(height, 180.0));
        assert!(left(10.0) > 0.9, "{}", left(10.0));
        assert!(left(54.0) < 0.5, "{}", left(54.0));
    }

    #[test]
    fn a_window_gets_no_sun_from_behind_the_wall() {
        let ground = 800.0 * 30_f64.to_radians().sin() * GROUND / 2.0;
        let window = south(0.0);
        let expected = ground * window.passes(DIFFUSE_ANGLE);
        assert!((window.heat(&sun(30.0, 0.0)) - expected).abs() < 1e-9);
        assert_eq!(window.heat(&Sunshine::NONE), 0.0);
    }
}
