//! Memory a process really accounts for: shared pages are divided among their users.
//! Reading it makes the kernel walk the process, so answers are kept for a while.

use super::procfs::{self, Proc, Table};
use perch_proto::ProcId;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a figure is good for.
const KEEP: Duration = Duration::from_secs(10);
/// Time spent renewing old figures in one scan. New processes are always read.
pub const BUDGET: Duration = Duration::from_millis(30);

/// Which figures to read, and for how long to go on.
#[derive(Clone, Copy)]
pub enum Renew {
    /// New processes all, then the oldest figures for as long as this.
    Aged(Duration),
    /// For the graphs: new processes, largest first, and those whose plain figures have
    /// moved so far that the last ones may not hold. All of it for as long as this, so
    /// that a storm of new processes costs no more; the rest stay plain until later.
    /// The very first time everything is read.
    Moved(Duration),
}

/// Whether `now` is far enough from `then` to say the memory is used differently.
fn moved(then: (u64, u64), now: (u64, u64)) -> bool {
    let far = |a: u64, b: u64| a.abs_diff(b) > a / 16 + (1 << 20);
    far(then.0, now.0) || far(then.1, now.1)
}

#[derive(Default)]
pub struct RealMemory {
    known: HashMap<ProcId, Known>,
}

#[derive(Clone, Copy)]
struct Known {
    at: Instant,
    /// `(RAM, swap)` as `status` gave them at that moment, to scale by in between.
    plain: (u64, u64),
    real: (u64, u64),
}

/// `real` as it would be now that the plain figure has moved from `then` to `now`.
fn scaled(real: u64, then: u64, now: u64) -> u64 {
    if then == 0 {
        return now;
    }
    ((real as f64 * now as f64 / then as f64) as u64).min(now)
}

impl RealMemory {
    /// Replaces the plain figures of the `wanted` processes with real ones.
    pub fn apply(&mut self, table: &mut Table, wanted: impl Fn(&Proc) -> bool, renew: Renew) {
        let mut buf = String::new();
        let read = |pid| procfs::real_memory(pid, &mut buf);
        self.apply_with(table, wanted, Instant::now(), renew, read);
    }

    fn apply_with(
        &mut self,
        table: &mut Table,
        wanted: impl Fn(&Proc) -> bool,
        now: Instant,
        renew: Renew,
        mut read: impl FnMut(u32) -> Option<(u64, u64)>,
    ) {
        let id = |p: &Proc| ProcId {
            pid: p.pid,
            start: p.stat.start,
        };
        let mut procs: Vec<&mut Proc> = table.0.values_mut().filter(|p| wanted(p)).collect();
        let first = self.known.is_empty();
        // Never read first, the largest of those leading, then the oldest.
        procs.sort_by_key(|p| {
            let at = self.known.get(&id(p)).map(|k| k.at);
            (at, std::cmp::Reverse(p.rss + p.swap), p.pid)
        });
        let mut kept = HashMap::with_capacity(procs.len());
        // The budget runs from the first renewal, so a stream of new processes cannot
        // use it all up: every scan renews at least the oldest figure.
        let mut renewing: Option<Instant> = None;
        for p in procs {
            let old = self.known.get(&id(p)).copied();
            let within = |budget| renewing.is_none_or(|since| since.elapsed() < budget);
            let due = match (renew, old) {
                (Renew::Aged(_), None) => true,
                (Renew::Aged(budget), Some(k)) => {
                    now.duration_since(k.at) >= KEEP && within(budget)
                }
                (Renew::Moved(budget), old) => {
                    old.is_none_or(|k| moved(k.plain, (p.rss, p.swap))) && (first || within(budget))
                }
            };
            if due && (old.is_some() || matches!(renew, Renew::Moved(_))) {
                renewing.get_or_insert_with(Instant::now);
            }
            let known = match (due, old) {
                // Unreadable processes keep their plain figures.
                (true, _) => match read(p.pid) {
                    Some(real) => Known {
                        at: now,
                        plain: (p.rss, p.swap),
                        real,
                    },
                    None => continue,
                },
                (false, Some(known)) => known,
                (false, None) => continue,
            };
            p.rss = scaled(known.real.0, known.plain.0, p.rss);
            p.swap = scaled(known.real.1, known.plain.1, p.swap);
            kept.insert(id(p), known);
        }
        self.known = kept;
    }
}

#[cfg(test)]
mod tests {
    use super::super::procfs::tests::{proc, table};
    use super::*;

    fn two_of(rss: u64, swap: u64) -> Table {
        let with = |pid| {
            let mut p = proc(pid, 1, "x", &["x"]);
            (p.rss, p.swap) = (rss, swap);
            p
        };
        table([with(2), with(3)])
    }

    fn figures(t: &Table, pid: u32) -> (u64, u64) {
        (t.0[&pid].rss, t.0[&pid].swap)
    }

    /// Applies with every read answering `answer`, and returns what was read.
    fn apply(
        memory: &mut RealMemory,
        t: &mut Table,
        now: Instant,
        budget: Duration,
        answer: Option<(u64, u64)>,
    ) -> Vec<u32> {
        let mut read = Vec::new();
        memory.apply_with(
            t,
            |_| true,
            now,
            Renew::Aged(budget),
            |pid| {
                read.push(pid);
                answer
            },
        );
        read
    }

    #[test]
    fn a_figure_is_kept_and_scaled_until_it_is_old() {
        let mut memory = RealMemory::default();
        let start = Instant::now();
        let mut t = two_of(1000, 100);
        assert_eq!(
            apply(&mut memory, &mut t, start, BUDGET, Some((600, 40))),
            [2, 3]
        );
        assert_eq!(figures(&t, 2), (600, 40));

        // Half as big again: the real figure follows without reading anything.
        let mut t = two_of(1500, 50);
        let soon = start + Duration::from_secs(5);
        assert_eq!(
            apply(&mut memory, &mut t, soon, BUDGET, None),
            Vec::<u32>::new()
        );
        assert_eq!(figures(&t, 2), (900, 20));

        let mut t = two_of(1500, 50);
        let later = start + KEEP;
        assert_eq!(
            apply(&mut memory, &mut t, later, BUDGET, Some((700, 0))),
            [2, 3]
        );
        assert_eq!(figures(&t, 2), (700, 0));
    }

    #[test]
    fn a_real_figure_never_exceeds_the_plain_one_and_missing_ones_stay_plain() {
        let mut memory = RealMemory::default();
        let mut t = two_of(100, 0);
        apply(&mut memory, &mut t, Instant::now(), BUDGET, Some((500, 9)));
        assert_eq!(figures(&t, 2), (100, 0));

        let mut memory = RealMemory::default();
        let mut t = two_of(100, 10);
        apply(&mut memory, &mut t, Instant::now(), BUDGET, None);
        assert_eq!(figures(&t, 2), (100, 10));
        assert!(memory.known.is_empty());
    }

    #[test]
    fn memory_that_was_all_swapped_out_shows_when_it_comes_back() {
        let mut memory = RealMemory::default();
        let start = Instant::now();
        apply(
            &mut memory,
            &mut two_of(0, 800),
            start,
            BUDGET,
            Some((0, 700)),
        );
        let mut t = two_of(400, 400);
        apply(&mut memory, &mut t, start, BUDGET, None);
        assert_eq!(figures(&t, 2), (400, 350));
    }

    #[test]
    fn new_processes_cannot_starve_the_renewals() {
        let mut memory = RealMemory::default();
        let start = Instant::now();
        apply(&mut memory, &mut two_of(10, 0), start, BUDGET, Some((5, 0)));

        // With no budget at all, each scan still renews one old figure, oldest first,
        // even while new processes keep arriving.
        let mut read = Vec::new();
        for scan in 1..=2u32 {
            let mut t = two_of(10, 0);
            let newcomer = 100 + scan;
            t.0.insert(newcomer, {
                let mut p = proc(newcomer, 1, "new", &["new"]);
                p.rss = 10;
                p
            });
            let now = start + KEEP * scan;
            read.push(apply(
                &mut memory,
                &mut t,
                now,
                Duration::ZERO,
                Some((5, 0)),
            ));
        }
        assert_eq!(read, [vec![101, 2], vec![102, 3]]);
    }

    #[test]
    fn the_graphs_read_again_only_what_has_moved() {
        let mut memory = RealMemory::default();
        let start = Instant::now();
        let mut reads = |rss: u64, swap: u64, after: u64| {
            let mut t = two_of(rss, swap);
            let mut read = 0;
            let now = start + KEEP * after as u32;
            memory.apply_with(
                &mut t,
                |_| true,
                now,
                Renew::Moved(BUDGET),
                |_| {
                    read += 1;
                    Some((rss / 2, swap))
                },
            );
            (read, figures(&t, 2))
        };
        assert_eq!(reads(64 << 20, 0, 0), (2, (32 << 20, 0)));
        // However old, a figure still holds while the plain one stays near it.
        assert_eq!(reads(66 << 20, 0, 100), (0, (33 << 20, 0)));
        assert_eq!(reads(80 << 20, 0, 101), (2, (40 << 20, 0)));
        assert_eq!(reads(80 << 20, 8 << 20, 102), (2, (40 << 20, 8 << 20)));
    }

    #[test]
    fn a_storm_of_new_processes_waits_its_turn_largest_first() {
        let mut memory = RealMemory::default();
        let mut scan = |sizes: &[(u32, u64)]| {
            let mut t = table(sizes.iter().map(|&(pid, rss)| {
                let mut p = proc(pid, 1, "new", &["new"]);
                p.rss = rss;
                p
            }));
            let mut read = Vec::new();
            let none = Renew::Moved(Duration::ZERO);
            memory.apply_with(
                &mut t,
                |_| true,
                Instant::now(),
                none,
                |pid| {
                    read.push(pid);
                    Some((1, 0))
                },
            );
            read
        };
        // The first time, everything.
        assert_eq!(scan(&[(2, 10)]), [2]);
        // With no time at all, one a scan, the largest of the new ones.
        assert_eq!(scan(&[(2, 10), (3, 20), (4, 30)]), [4]);
        assert_eq!(scan(&[(2, 10), (3, 20), (4, 30)]), [3]);
    }
}
