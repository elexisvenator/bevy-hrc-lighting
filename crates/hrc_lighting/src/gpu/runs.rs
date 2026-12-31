//! Which rays and cones lighting some cells takes, as runs of rows: one for
//! each direction and probe column of a level that has any. The ray and merge
//! passes dispatch over a table of them (`runs.wesl`).
//!
//! Everything a cell reads lies along the directions it reads it from, so a
//! direction's rows are only needed on the side of the cells it comes from:
//! steep rays above the view when they fall towards it, and not when they
//! climb. A rectangle round all a level needs covers half as much again.

use glam::{IVec2, UVec2};

use super::view::Area;
use crate::reference::hrc::rays::{HALVED_LEVEL, TRACED_LEVELS, ray_offset, row_step};

/// Rows from the first up to but not including the second, none if that's
/// not after it.
type Rows = (i32, i32);

const NONE: Rows = (i32::MAX, i32::MIN);

fn both(a: Rows, b: Rows) -> Rows {
    (a.0.min(b.0), a.1.max(b.1))
}

fn moved(rows: Rows, by: i32) -> Rows {
    if rows.0 >= rows.1 {
        return NONE;
    }
    (rows.0 + by, rows.1 + by)
}

/// The rows of the first level on every other row that `rows` one level
/// down blends (`beside` in `rows.wesl`).
fn beside(rows: Rows, height: i32) -> Rows {
    if rows.0 >= rows.1 {
        return NONE;
    }
    let last = rows.1 - 1;
    let up = (last + (last & 1)).min(height - 2).max(last & !1);
    (rows.0 & !1, up + 1)
}

/// One level's rays or cones, by direction, then stored column.
struct Level {
    n: u32,
    ways: u32,
    columns: u32,
    rows: Vec<Rows>,
}

impl Level {
    fn new(n: u32, ways: u32, width: u32) -> Self {
        let columns = width.div_ceil(1 << n) - 1;
        Self {
            n,
            ways,
            columns,
            rows: vec![NONE; (ways * columns) as usize],
        }
    }

    fn at(&self, way: u32, column: u32) -> Rows {
        self.rows[(way * self.columns + column) as usize]
    }

    /// Adds `rows` of the column at `x`, if that's stored.
    fn add(&mut self, way: u32, x: i32, rows: Rows) {
        let column = (x >> self.n) - 1;
        if rows.0 < rows.1 && (0..self.columns as i32).contains(&column) {
            let at = (way * self.columns + column as u32) as usize;
            self.rows[at] = both(self.rows[at], rows);
        }
    }

    fn x(&self, column: u32) -> i32 {
        (column as i32 + 1) << self.n
    }
}

/// A run of stored rows: `Run` in `runs.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    /// A ray's direction, or a pair of rays or cones.
    pub way: u32,
    pub column: u32,
    /// The first stored row, and how many.
    pub first: u32,
    pub count: u32,
}

/// The most rows a run in the table has (`runs.wesl`): longer ones are
/// several there, so that short ones leave few threads idle. With 64, the
/// GPU takes 1% less, but the table is twice as big to write when the view
/// moves.
const CHUNK: u32 = 128;

/// Set in a run's first word if it carries on in the next.
const CARRIES_ON: u32 = 1 << 14;

/// Whether the passes work out level `n`'s rays 2j and 2j + 1 together, which
/// begin with the same shorter rays (`extend.wesl`).
fn paired_rays(n: u32) -> bool {
    n > TRACED_LEVELS
}

/// The rows by which the longer of rays 2j and 2j + 1 of level `n` passes the
/// grid.
fn most_rise(n: u32, j: u32) -> u32 {
    let rise = |k| ray_offset(n, k).y.unsigned_abs();
    rise(2 * j).max(rise(2 * j + 1))
}

impl Run {
    /// How many runs it is in the table.
    fn chunks(self) -> u32 {
        self.count.div_ceil(CHUNK)
    }

    /// How many rows its last chunk has.
    fn rest(self) -> u32 {
        (self.count - 1) % CHUNK + 1
    }
}

/// Room at the end of `words` for the chunks `runs` make, two words each.
fn room<'a>(runs: &[Run], words: &'a mut Vec<u32>) -> &'a mut [[u32; 2]] {
    let start = words.len();
    let chunks: u32 = runs.iter().map(|run| run.chunks()).sum();
    words.resize(start + 2 * chunks as usize, 0);
    words[start..].as_chunks_mut().0
}

// The two below run each time the view moves, over tens of thousands of
// chunks, hence the plain loops.

/// `runs` as in the table: their words, and how many chunks they make.
pub(super) fn table(runs: &[Run], words: &mut Vec<u32>) -> u32 {
    let room = room(runs, words);
    let mut at = 0;
    for run in runs {
        let chunks = &mut room[at..at + run.chunks() as usize];
        at += chunks.len();
        let way = run.way | CARRIES_ON | run.column << 16;
        let rows = run.first | CHUNK << 16;
        for (i, chunk) in chunks.iter_mut().enumerate() {
            *chunk = [way, rows + i as u32 * CHUNK];
        }
        let last = chunks.len() - 1;
        chunks[last][0] &= !CARRIES_ON;
        chunks[last][1] -= (CHUNK - run.rest()) << 16;
    }
    at as u32
}

/// [`table`] for traced rays: by block of the grid, every direction of one
/// before the next's, so that what they read of the scene is still in the
/// GPU's cache. (They don't look to the runs beside them.)
pub(super) fn table_by_place(runs: &[Run], words: &mut Vec<u32>) -> u32 {
    let room = room(runs, words);
    // By four columns, then by CHUNK rows.
    let down = runs.iter().map(|r| r.first / CHUNK + r.chunks()).max();
    let down = down.unwrap_or(0) as usize;
    let across = runs.iter().map(|r| r.column / 4 + 1).max().unwrap_or(0);
    let block = |run: &Run| run.column as usize / 4 * down + (run.first / CHUNK) as usize;
    let mut starts = vec![0; across as usize * down + 1];
    for run in runs {
        for count in &mut starts[block(run) + 1..][..run.chunks() as usize] {
            *count += 1;
        }
    }
    for i in 1..starts.len() {
        starts[i] += starts[i - 1];
    }
    for run in runs {
        let way = run.way | run.column << 16;
        let chunks = run.chunks();
        for (i, start) in (0..).zip(&mut starts[block(run)..][..chunks as usize]) {
            let count = if i + 1 == chunks { run.rest() } else { CHUNK };
            room[*start] = [way, (run.first + i * CHUNK) | count << 16];
            *start += 1;
        }
    }
    room.len() as u32
}

/// Threads for `chunks` of them.
pub(super) fn threads(chunks: u32) -> u32 {
    chunks * CHUNK
}

/// What a quadrant works out to light some cells.
pub(super) struct Runs {
    /// By level: a run per ray direction, or pair of them ([`paired_rays`]),
    /// and column.
    pub rays: Vec<Vec<Run>>,
    /// By level: a run per pair of cones and column.
    pub cones: Vec<Vec<Run>>,
}

/// A grid as one quadrant sees it, and its cascade.
#[derive(Clone, Copy)]
pub(super) struct Cascade {
    pub local: UVec2,
    pub stop: u32,
    pub stop_rays: bool,
}

impl Cascade {
    /// Everything a level stores.
    pub fn all(self) -> Runs {
        let height = self.local.y;
        let levels = 0..=self.stop;
        let rays = levels.clone().map(|n| {
            let step = row_step(n) as u32;
            if paired_rays(n) {
                let pairs = Level::new(n, (1 << (n - 1)) + 1, self.local.x);
                return runs(&pairs, |j, _| (0, (height + most_rise(n, j)) / step));
            }
            let level = Level::new(n, (1 << n) + 1, self.local.x);
            runs(&level, |k, _| {
                (0, (height + ray_offset(n, k).y.unsigned_abs()) / step)
            })
        });
        let cones = levels.map(|n| {
            let level = Level::new(n, (1 << n) / 2, self.local.x);
            runs(&level, |_, _| (0, height / row_step(n) as u32))
        });
        Runs {
            rays: rays.collect(),
            cones: cones.collect(),
        }
    }

    /// What lighting `cells` reads, directly or not. It follows the passes
    /// down: what each reads of a level, from what's read of its output.
    pub fn needed(self, cells: Area) -> Runs {
        let IVec2 {
            x: width,
            y: height,
        } = self.local.as_ivec2();
        let inside = |rows: Rows| (rows.0.max(0), rows.1.min(height));
        let level = |n: u32, ways: u32| Level::new(n, ways, self.local.x);
        let mut cones: Vec<Level> = (0..=self.stop).map(|n| level(n, 1 << n)).collect();
        let mut rays: Vec<Level> = (0..=self.stop).map(|n| level(n, (1 << n) + 1)).collect();

        // Each cell reads the level-0 probe one along.
        for x in cells.min.x + 1..(cells.max.x + 1).min(width) {
            cones[0].add(0, x, (cells.min.y, cells.max.y));
        }
        // Equations 14 to 17, as `merged` in `merging.wesl`.
        for n in 0..self.stop {
            let up = n + 1;
            let blends = up == HALVED_LEVEL;
            let (below, above) = cones.split_at_mut(up as usize);
            let (here, above) = (&below[n as usize], &mut above[0]);
            for c in 0..here.ways {
                for column in 0..here.columns {
                    let rows = here.at(c, column);
                    let x = here.x(column);
                    let odd = (x >> n) & 1 == 1;
                    for (half, along) in [(2 * c + 1, c + 1), (2 * c, c)] {
                        if odd {
                            rays[n as usize].add(along, x, rows);
                            let by = ray_offset(n, along);
                            let mut far = inside(moved(rows, by.y));
                            if blends {
                                far = beside(far, height);
                            }
                            above.add(half, x + by.x, far);
                        } else {
                            // The merge blends what whole rows beside it make.
                            let rows = if blends { beside(rows, height) } else { rows };
                            rays[up as usize].add(2 * along, x, rows);
                            above.add(half, x, rows);
                            let by = ray_offset(up, 2 * along);
                            above.add(half, x + by.x, inside(moved(rows, by.y)));
                        }
                    }
                }
            }
        }
        // At the stop, a cone sees what its edge rays do.
        if self.stop_rays {
            let top = &cones[self.stop as usize];
            for c in 0..top.ways {
                for column in 0..top.columns {
                    for k in [c, c + 1] {
                        rays[self.stop as usize].add(k, top.x(column), top.at(c, column));
                    }
                }
            }
        }
        // Equations 18 to 20, as `extended` in `extend.wesl`.
        for n in (3..=self.stop).rev() {
            let (below, here) = rays.split_at_mut(n as usize);
            let (below, here) = (&mut below[n as usize - 1], &here[0]);
            for k in 0..here.ways {
                let halves = [k.div_ceil(2), k / 2];
                for column in 0..here.columns {
                    let mut rows = here.at(k, column);
                    let x = here.x(column);
                    if n == HALVED_LEVEL && rows.0 < rows.1 {
                        rows = (rows.0 - 1, rows.1 + 1);
                    }
                    for (first, then) in [(halves[0], halves[1]), (halves[1], halves[0])] {
                        let by = ray_offset(n - 1, first);
                        below.add(first, x, rows);
                        below.add(then, x + by.x, moved(rows, by.y));
                    }
                }
            }
        }

        let rays = rays.iter().map(|level| {
            let step = row_step(level.n) as u32;
            if paired_rays(level.n) {
                let pairs = Level::new(level.n, level.ways / 2 + 1, self.local.x);
                return runs(&pairs, |j, column| {
                    let mut rows = level.at(2 * j, column);
                    if 2 * j + 1 < level.ways {
                        rows = both(rows, level.at(2 * j + 1, column));
                    }
                    // Rows are counted from as far above the grid as the odd
                    // ray climbs (`ray_pair_place` in `runs.wesl`).
                    let climb = ray_offset(level.n, 2 * j + 1).y.max(0);
                    let (first, end) = moved(rows, climb);
                    let end = end.min(height + most_rise(level.n, j) as i32);
                    (
                        first.max(0) as u32 / step,
                        (end.max(0) as u32).div_ceil(step),
                    )
                });
            }
            runs(level, |k, column| {
                let rise = ray_offset(level.n, k).y;
                // Stored rows start as far above the grid as the ray climbs.
                let (first, end) = moved(level.at(k, column), rise.max(0));
                let end = end.min(height + rise.abs());
                (
                    first.max(0) as u32 / step,
                    (end.max(0) as u32).div_ceil(step),
                )
            })
        });
        let pairs = cones.iter().map(|level| {
            let step = row_step(level.n) as u32;
            let halved = Level::new(level.n, level.ways / 2, self.local.x);
            runs(&halved, |j, column| {
                let (first, end) = both(level.at(2 * j, column), level.at(2 * j + 1, column));
                if first >= end {
                    return (0, 0);
                }
                let (mut first, mut end) = (first as u32 / step, (end as u32).div_ceil(step));
                if level.n + 1 == HALVED_LEVEL {
                    // From an even row to an even row, so odd ones have
                    // both rows they blend beside them.
                    first &= !1;
                    end = (end | 1).min(height as u32);
                }
                (first, end)
            })
        });
        Runs {
            rays: rays.collect(),
            cones: pairs.collect(),
        }
    }
}

/// A run for each direction and column of `level` with any rows, which
/// `rows` gives: the first stored one, and the one after the last.
fn runs(level: &Level, rows: impl Fn(u32, u32) -> (u32, u32)) -> Vec<Run> {
    let mut all = Vec::with_capacity((level.ways * level.columns) as usize);
    for way in 0..level.ways {
        for column in 0..level.columns {
            let (first, end) = rows(way, column);
            if first < end {
                all.push(Run {
                    way,
                    column,
                    first,
                    count: end - first,
                });
            }
        }
    }
    all
}
