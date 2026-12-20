//! Two original expression sets. Coordinates are relative to the upper lip.
use super::{Art, FillRule, Path, PathBuilder, Pose, paint};
#[cfg(test)]
mod review;

const CHARCOAL: [u8; 3] = [49, 48, 52];
const ENAMEL: [u8; 3] = [255, 254, 252];
const SHADE: [u8; 3] = [229, 227, 229];
const RED: [u8; 3] = [239, 55, 66];
const LIGHT: [u8; 3] = [255, 100, 103];

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Expression {
    Toon,
    Comic,
}

// Cubic segments, with a shared origin for the silhouette and its details.
fn curve(x: i16, y: i16, segments: &[[i16; 6]]) -> Path {
    let mut path = PathBuilder::new();
    path.move_to(x.into(), y.into());
    for coords in segments {
        let [a, b, c, d, e, f] = coords.map(f32::from);
        path.cubic_to(a, b, c, d, e, f);
    }
    path.finish().unwrap()
}

fn silhouette(p: Pose, comic: bool) -> Path {
    use Pose::*;
    match (p, comic) {
        (Rest, false) => curve(-72, -3, &[[-41, 2, 38, 4, 72, -4]]),
        (Rest, true) => curve(-82, -8, &[[-43, 9, 38, 13, 87, -20]]),
        (Closed, false) => curve(-85, 1, &[[-37, 0, -18, -4, 0, -1], [24, 3, 42, -2, 85, 0]]),
        (Closed, true) => curve(-90, -1, &[[-47, 5, -25, -7, 4, 0], [37, 6, 56, -4, 92, -7]]),
        (Other, false) => curve(
            -80,
            4,
            &[[-58, -5, 50, -5, 80, 2], [60, 27, -54, 29, -80, 4]],
        ),
        (Other, true) => curve(
            -92,
            0,
            &[[-62, -5, 42, 5, 92, -12], [77, 27, -56, 39, -92, 0]],
        ),
        (Medium, false) => curve(
            -92,
            0,
            &[[-51, -3, 42, 1, 93, -4], [78, 72, -73, 72, -92, 0]],
        ),
        (Medium, true) => curve(
            -104,
            -8,
            &[
                [-52, 2, 54, 0, 105, -20],
                [91, 28, 47, 63, 2, 64],
                [-54, 66, -92, 31, -104, -8],
            ],
        ),
        (Open, false) => curve(
            -97,
            -3,
            &[
                [-49, 1, 47, 2, 97, -5],
                [92, 57, 55, 104, 4, 105],
                [-52, 106, -88, 57, -97, -3],
            ],
        ),
        (Open, true) => curve(
            -112,
            -13,
            &[
                [-58, 3, 58, 0, 112, -25],
                [101, 36, 70, 120, 21, 130],
                [-40, 142, -92, 60, -112, -13],
            ],
        ),
        (E, false) => curve(
            -109,
            -4,
            &[[-58, 4, 54, 2, 109, -7], [93, 50, -88, 55, -109, -4]],
        ),
        (E, true) => curve(
            -122,
            -12,
            &[[-60, 6, 59, 2, 123, -26], [116, 51, -88, 73, -122, -12]],
        ),
        (Clenched, false) => curve(
            -94,
            2,
            &[
                [-90, -14, -44, 2, 2, 0],
                [62, -2, 95, -16, 95, 0],
                [95, 40, -92, 45, -94, 2],
            ],
        ),
        (Clenched, true) => curve(
            -117,
            -7,
            &[
                [-106, -22, -73, 2, -3, 0],
                [80, -2, 103, -34, 117, -19],
                [140, 14, 66, 42, 3, 42],
                [-60, 43, -133, 19, -117, -7],
            ],
        ),
        (Teeth, false) => curve(
            -77,
            0,
            &[
                [-40, -6, 39, -6, 78, -1],
                [67, 13, 54, 30, 31, 31],
                [4, 24, -15, 24, -35, 31],
                [-58, 25, -67, 16, -77, 0],
            ],
        ),
        (Teeth, true) => curve(
            -94,
            -5,
            &[
                [-37, 3, 44, -2, 93, -15],
                [78, 14, 55, 30, 29, 39],
                [3, 29, -16, 30, -35, 38],
                [-64, 33, -81, 14, -94, -5],
            ],
        ),
        (L, false) => curve(
            -85,
            0,
            &[[-51, -7, 43, -6, 85, -2], [73, 93, -68, 97, -85, 0]],
        ),
        (L, true) => curve(
            -98,
            -7,
            &[
                [-52, 3, 51, 2, 100, -18],
                [85, 39, 50, 86, 6, 88],
                [-43, 91, -83, 41, -98, -7],
            ],
        ),
        (Rr, false) => curve(
            -66,
            11,
            &[
                [-49, -10, 49, -10, 66, 11],
                [64, 39, 27, 64, 1, 62],
                [-37, 61, -63, 38, -66, 11],
            ],
        ),
        (Rr, true) => curve(
            -77,
            7,
            &[
                [-40, -12, 28, 7, 79, -10],
                [72, 28, 38, 78, 6, 74],
                [-40, 68, -62, 40, -77, 7],
            ],
        ),
        (Hush, false) => curve(
            -53,
            9,
            &[
                [-31, -8, 32, -8, 53, 9],
                [64, 25, 31, 49, 1, 48],
                [-35, 48, -62, 27, -53, 9],
            ],
        ),
        (Hush, true) => curve(
            -64,
            8,
            &[
                [-30, -14, 31, 0, 62, 0],
                [73, 19, 40, 58, 7, 59],
                [-32, 59, -76, 27, -64, 8],
            ],
        ),
        (Uh, false) => curve(
            -74,
            5,
            &[
                [-52, -6, 42, -7, 74, 3],
                [70, 48, 39, 80, 2, 79],
                [-40, 79, -70, 43, -74, 5],
            ],
        ),
        (Uh, true) => curve(
            -89,
            2,
            &[
                [-46, -9, 45, 5, 90, -10],
                [80, 40, 43, 98, 15, 99],
                [-28, 103, -70, 58, -89, 2],
            ],
        ),
        (O, false) => curve(
            0,
            -6,
            &[
                [41, -7, 55, 25, 54, 53],
                [54, 90, 30, 110, 0, 110],
                [-32, 110, -55, 89, -54, 54],
                [-54, 22, -37, -5, 0, -6],
            ],
        ),
        (O, true) => curve(
            9,
            -9,
            &[
                [55, -13, 70, 32, 63, 82],
                [57, 124, 23, 137, -10, 127],
                [-62, 113, -79, 74, -52, 32],
                [-35, 6, -14, -7, 9, -9],
            ],
        ),
        (U, false) => curve(0, -4, &[[42, -5, 46, 74, 1, 74], [-43, 74, -44, -3, 0, -4]]),
        (U, true) => curve(7, -6, &[[50, -9, 54, 90, 0, 84], [-56, 78, -42, -1, 7, -6]]),
        (Pucker, false) => curve(
            -20,
            11,
            &[[-20, -5, 21, -4, 20, 11], [20, 38, -19, 38, -20, 11]],
        ),
        (Pucker, true) => curve(
            -25,
            13,
            &[[-26, -5, 21, -9, 25, 8], [30, 42, -25, 48, -25, 13]],
        ),
    }
}

// A narrow shadow at the gum line, without divisions between teeth.
fn upper(art: &mut Art, w: i16, y: i16, tilt: i16) {
    for (dy, color) in [(-9, SHADE), (5, ENAMEL)] {
        let path = curve(
            -w,
            -4,
            &[
                [-w / 2, dy + 5, w / 2, dy + 4, w, -tilt - 4],
                [w - 6, y - tilt, w / 2, y, 0, y],
                [-w / 2, y, -w + 7, y - 1, -w, -4],
            ],
        );
        art.inside(&path, color);
    }
}

fn tongue(art: &mut Art, x: i16, y: i16, w: i16, tilt: i16) {
    let edge = curve(
        x - w,
        y + 26,
        &[
            [
                x - w / 2,
                y - 9,
                x + w / 2,
                y - 9 - tilt,
                x + w,
                y + 26 - tilt,
            ],
            [x + w, 180, x - w, 180, x - w, y + 26],
        ],
    );
    art.inside(&edge, RED);
    let shine = curve(
        x - w + 8,
        y + 20,
        &[
            [
                x - w / 2,
                y - 8,
                x + w / 2,
                y - 8 - tilt,
                x + w - 9,
                y + 17 - tilt,
            ],
            [x + w / 2, y + 5 - tilt, x - w / 2, y + 4, x - w + 8, y + 20],
        ],
    );
    art.inside(&shine, LIGHT);
}

pub(super) fn draw(art: &mut Art, pose: Pose, set: Expression) {
    use Pose::*;
    let comic = set == Expression::Comic;
    let original = silhouette(pose, comic);
    let edge = art.bend.path(&original);
    if matches!(pose, Rest | Closed) {
        art.line(&edge, if pose == Rest { 5. } else { 8. }, CHARCOAL);
        return;
    }
    art.mask
        .fill_path(&edge, FillRule::Winding, true, art.transform);
    art.pix.fill_path(
        &edge,
        &paint(CHARCOAL),
        FillRule::Winding,
        art.transform,
        None,
    );
    match pose {
        Open | Medium | Uh | E | Hush | Teeth | L | Rr | Clenched => {
            let (w, h, tilt) = match (pose, comic) {
                (Open, false) => (87, 21, 3),
                (Open, true) => (108, 25, 22),
                (Medium, false) => (81, 14, 4),
                (Medium, true) => (100, 18, 19),
                (Uh, false) => (60, 14, 0),
                (Uh, true) => (78, 17, 9),
                (E, false) => (100, 14, 7),
                (E, true) => (117, 18, 25),
                (Hush, false) => (44, 15, 0),
                (Hush, true) => (56, 20, 6),
                (Teeth, false) => (61, 24, 1),
                (Teeth, true) => (78, 29, 12),
                (L, false) => (75, 16, 2),
                (L, true) => (91, 18, 17),
                (Rr, false) => (52, 10, 0),
                (Rr, true) => (68, 12, 9),
                (Clenched, false) => (86, 14, 2),
                (Clenched, true) => (109, 18, 19),
                _ => unreachable!(),
            };
            upper(art, w, h, tilt);
            if matches!(pose, Clenched | E) {
                let gap = if pose == Clenched { 6 } else { 13 };
                let y = h + gap;
                let half = if pose == Clenched { w - 3 } else { w - 12 };
                let lower = curve(
                    -half,
                    y - 9,
                    &[
                        [-half / 2, y + 4, half / 2, y + 6, half, y - 8 - tilt],
                        [half, 54, -half, 65, -half, y - 9],
                    ],
                );
                art.inside(&lower, ENAMEL);
            }
        }
        Other | O | U | Pucker => (),
        Rest | Closed => unreachable!(),
    }
    match (pose, comic) {
        (Open, false) => tongue(art, 4, 78, 79, 4),
        (Open, true) => tongue(art, 58, 102, 105, 47),
        (Medium, false) => tongue(art, 4, 42, 64, 0),
        (Medium, true) => tongue(art, 36, 49, 80, 16),
        (Uh, false) => tongue(art, 6, 63, 61, 1),
        (Uh, true) => tongue(art, 42, 76, 88, 31),
        (O, false) => tongue(art, 0, 96, 55, 0),
        (O, true) => tongue(art, 6, 99, 77, -14),
        (Rr, false) => tongue(art, -13, 41, 44, 7),
        (Rr, true) => tongue(art, -14, 44, 56, -17),
        (L, _) => {
            let shift = if comic { 14 } else { 0 };
            art.inside(
                &curve(
                    -49,
                    99,
                    &[
                        [-35, 65, -30, 39, -25 + shift, 21],
                        [-20 + shift, 1, 17 + shift, 1, 21 + shift, 21],
                        [24 + shift, 43, 42, 57, 58, 98],
                    ],
                ),
                RED,
            );
            art.inside(
                &curve(
                    -24 + shift,
                    34,
                    &[
                        [-23 + shift, 5, 10 + shift, 1, 16 + shift, 22],
                        [3 + shift, 11, -11 + shift, 15, -24 + shift, 34],
                    ],
                ),
                LIGHT,
            );
        }
        _ => (),
    }
    art.line(&edge, if comic { 6. } else { 5. }, CHARCOAL);
}
