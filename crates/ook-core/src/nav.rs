//! The page strip's navigator: where each page turn and jump lands, across chapters.

use crate::anchor::{Position, TextAnchor};

/// A page in the strip: a spine item and a page (0-based) of its laid-out content document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub spine_index: usize,
    pub page: usize,
}

/// Where in a content document an awaited landing goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Its first page.
    Start,
    /// Its last page.
    End,
    /// The page holding this text anchor (a stored reading position).
    Anchor(TextAnchor),
    /// The page holding the element with this `id` (a ToC entry or a link).
    Fragment(String),
}

/// The answer to a turn, a jump or a chapter being laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    /// Nothing changes: a turn at the book's first or last page.
    Stay,
    /// The reader is now on `spot`. `target` is the awaited target when the spot is exactly it,
    /// with no turns on top, so the caller can commit the target's anchor (a fragment's, say)
    /// rather than the page's first char.
    Land { spot: Spot, target: Option<Target> },
    /// The landing waits for this spine item to be laid out. The old spot stays current.
    Await { spine_index: usize },
}

/// A landing waiting for a chapter's page count: `offset` pages from `target` in `spine_index`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Awaited {
    pub spine_index: usize,
    pub target: Target,
    pub offset: isize,
}

/// The page strip's navigator: spots `(spine index, page)` over the whole spine, with each
/// chapter's page count once it's laid out. Synchronous and free of UI.
#[derive(Clone, Debug)]
pub struct Navigator {
    page_counts: Vec<Option<usize>>,
    spot: Option<Spot>,
    awaited: Option<Awaited>,
}

impl Navigator {
    /// A navigator over `spine_count` items (at least one), awaiting the landing at `start`: the
    /// stored position's anchor, or the book's first page when there's none. A stored spine
    /// index past the end opens at the book start too, since a re-imported book can have a
    /// shorter spine than the position was saved against.
    pub fn open(spine_count: usize, start: Option<Position>) -> Navigator {
        let awaited = match start {
            Some(position) if position.spine_index < spine_count => Awaited {
                spine_index: position.spine_index,
                target: Target::Anchor(position.anchor),
                offset: 0,
            },
            _ => Awaited {
                spine_index: 0,
                target: Target::Start,
                offset: 0,
            },
        };
        Navigator {
            page_counts: vec![None; spine_count.max(1)],
            spot: None,
            awaited: Some(awaited),
        }
    }

    /// A page turn of `delta` pages (negative goes back). A turn made while a landing is
    /// awaited adds to that landing's offset, so no turn is dropped or repeated. Turns never go
    /// past the book's first or last page.
    pub fn turn(&mut self, delta: isize) -> Move {
        let (before_spot, before_awaited) = (self.spot, self.awaited.clone());
        let (spine_index, from, offset) = match (self.awaited.take(), self.spot) {
            (Some(awaited), _) => (
                awaited.spine_index,
                From::Target(awaited.target),
                awaited.offset + delta,
            ),
            (None, Some(spot)) => (spot.spine_index, From::Page(spot.page), delta),
            (None, None) => return Move::Stay,
        };
        let next = self.settle(spine_index, from, offset, None::<fn(&Target) -> usize>);
        let unchanged = match &next {
            Move::Land { spot, .. } => before_awaited.is_none() && before_spot == Some(*spot),
            Move::Await { .. } => self.awaited == before_awaited,
            Move::Stay => true,
        };
        if unchanged { Move::Stay } else { next }
    }

    /// A jump to `target` in `spine_index` (a ToC entry, a link): a landing awaited until that
    /// chapter is laid out, or resolved through `resolve` at once if it is. It replaces any
    /// landing awaited before. A spine index past the end is ignored.
    pub fn jump(&mut self, spine_index: usize, target: Target, resolve: impl FnOnce(&Target) -> usize) -> Move {
        if spine_index >= self.page_counts.len() {
            return Move::Stay;
        }
        self.awaited = None;
        self.settle(spine_index, From::Target(target), 0, Some(resolve))
    }

    /// Chapter `spine_index` is laid out into `page_count` pages (an empty or broken document is
    /// still one page). If the awaited landing is in it, it lands now, its offset applied and
    /// clamped to the strip, or carries on to await a further chapter. `resolve` gives the page
    /// of an [`Target::Anchor`] or [`Target::Fragment`] target (a missing fragment's is 0).
    ///
    /// Laying a chapter out again replaces its count. The caller re-lands the current spot
    /// (with [`Navigator::jump`] to its anchor) when the chapter it's in is laid out again.
    pub fn laid_out(&mut self, spine_index: usize, page_count: usize, resolve: impl FnOnce(&Target) -> usize) -> Move {
        let Some(count) = self.page_counts.get_mut(spine_index) else {
            return Move::Stay;
        };
        *count = Some(page_count.max(1));
        match self.awaited.take() {
            Some(awaited) if awaited.spine_index == spine_index => {
                self.settle(spine_index, From::Target(awaited.target), awaited.offset, Some(resolve))
            }
            other => {
                self.awaited = other;
                Move::Stay
            }
        }
    }

    /// The spot the reader is on, once anything has landed. While a landing is awaited it's
    /// still the old spot, the page left on screen.
    pub fn spot(&self) -> Option<Spot> {
        self.spot
    }

    /// The landing waiting for a chapter to be laid out, if any.
    pub fn awaited(&self) -> Option<&Awaited> {
        self.awaited.as_ref()
    }

    /// Walks `offset` pages from `from` in `spine_index`, across chapters and clamped to the
    /// strip, and lands, or awaits the first chapter on the way whose page count is unknown.
    fn settle<F: FnOnce(&Target) -> usize>(
        &mut self,
        mut spine_index: usize,
        mut from: From,
        mut offset: isize,
        mut resolve: Option<F>,
    ) -> Move {
        let last_spine = self.page_counts.len() - 1;
        // Whether the walk has left the target it started from for a neighbour's start or end.
        let mut carried = false;
        loop {
            let count = self.page_counts[spine_index];
            // The page `from` names, or wait for the chapter if that needs its page count.
            let base = match (&from, count) {
                (From::Page(page), _) => *page,
                (From::Target(Target::Start), _) => 0,
                (From::Target(Target::End), Some(count)) => count - 1,
                // Past the end of an unknown chapter is the next chapter's start.
                (From::Target(Target::End), None) if offset > 0 => {
                    if spine_index == last_spine {
                        // Clamped at the book's last page, whatever its number turns out to be.
                        return self.wait(spine_index, from, 0);
                    }
                    (spine_index, from, offset) = (spine_index + 1, From::Target(Target::Start), offset - 1);
                    carried = true;
                    continue;
                }
                (From::Target(target), Some(_)) => match resolve.take() {
                    Some(resolve) => resolve(target),
                    None => unreachable!("an anchor or fragment target is only awaited in an unknown chapter"),
                },
                (From::Target(_), None) => return self.wait(spine_index, from, offset),
            };
            let mut page = base as isize + offset;
            if page < 0 {
                if spine_index > 0 {
                    (spine_index, from, offset) = (spine_index - 1, From::Target(Target::End), page + 1);
                    carried = true;
                    continue;
                }
                // Clamped at the book's first page.
                (page, offset) = (0, -(base as isize));
            }
            let Some(count) = count else {
                return self.wait(spine_index, from, offset);
            };
            if page as usize >= count {
                if spine_index < last_spine {
                    (spine_index, from, offset) = (spine_index + 1, From::Target(Target::Start), page - count as isize);
                    carried = true;
                    continue;
                }
                // Clamped at the book's last page.
                (page, offset) = ((count - 1) as isize, (count - 1) as isize - base as isize);
            }
            let spot = Spot {
                spine_index,
                page: page as usize,
            };
            self.spot = Some(spot);
            self.awaited = None;
            let target = match from {
                From::Target(target) if offset == 0 && !carried => Some(target),
                _ => None,
            };
            return Move::Land { spot, target };
        }
    }

    fn wait(&mut self, spine_index: usize, from: From, offset: isize) -> Move {
        let From::Target(target) = from else {
            unreachable!("a page is only named in a laid-out chapter")
        };
        self.awaited = Some(Awaited {
            spine_index,
            target,
            offset,
        });
        Move::Await { spine_index }
    }
}

/// Where a walk starts in a chapter: a known page, or a target that may need the page count.
enum From {
    Page(usize),
    Target(Target),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(spine_index: usize, page: usize) -> Spot {
        Spot { spine_index, page }
    }

    fn land(spine_index: usize, page: usize) -> Move {
        Move::Land {
            spot: spot(spine_index, page),
            target: None,
        }
    }

    /// Resolves nothing: the targets these tests await are `Start` and `End`.
    fn no_fragment(target: &Target) -> usize {
        panic!("nothing to resolve: {target:?}")
    }

    /// A navigator over `spine_count` items, on `at` with `pages` laid out per chapter.
    fn on(spine_count: usize, pages: &[(usize, usize)], at: Spot) -> Navigator {
        let mut nav = Navigator::open(
            spine_count,
            Some(Position {
                spine_index: at.spine_index,
                anchor: TextAnchor::default(),
            }),
        );
        for &(spine_index, count) in pages {
            nav.laid_out(spine_index, count, |_| at.page);
        }
        assert_eq!(nav.spot(), Some(at));
        nav
    }

    // Ported from ook-reader's `nav.rs`, reshaped for the page strip: a turn across a boundary
    // lands on the neighbour's first or last page when it's laid out, and awaits it otherwise.
    #[test]
    fn page_nav_rolls_over_chapter_boundaries() {
        let mut nav = on(15, &[(0, 3)], spot(0, 0));
        assert_eq!(nav.turn(1), land(0, 1));
        assert_eq!(nav.turn(1), land(0, 2));
        assert_eq!(nav.turn(-1), land(0, 1));

        // Into laid-out neighbours, both ways.
        let mut nav = on(15, &[(0, 3), (1, 4), (2, 5)], spot(1, 3));
        assert_eq!(nav.turn(1), land(2, 0));
        assert_eq!(nav.turn(-1), land(1, 3));
        assert_eq!(nav.turn(-3), land(1, 0));
        assert_eq!(nav.turn(-1), land(0, 2));

        // Into a neighbour not laid out yet: its first page forward, its last page back.
        let mut nav = on(15, &[(4, 3)], spot(4, 2));
        assert_eq!(nav.turn(1), Move::Await { spine_index: 5 });
        assert_eq!(nav.spot(), Some(spot(4, 2)));
        assert_eq!(nav.laid_out(5, 7, no_fragment), land(5, 0).with_target(Target::Start));

        let mut nav = on(15, &[(4, 3)], spot(4, 0));
        assert_eq!(nav.turn(-1), Move::Await { spine_index: 3 });
        assert_eq!(nav.laid_out(3, 6, no_fragment), land(3, 5).with_target(Target::End));
    }

    // New (#58): fast tapping while a chapter is being laid out neither drops nor repeats a turn.
    #[test]
    fn turns_while_landing_add_up() {
        // Two forward turns while awaiting chapter 5 land on its page 1.
        let mut nav = on(15, &[(4, 3)], spot(4, 2));
        assert_eq!(nav.turn(1), Move::Await { spine_index: 5 });
        assert_eq!(nav.turn(1), Move::Await { spine_index: 5 });
        assert_eq!(nav.spot(), Some(spot(4, 2)));
        assert_eq!(nav.laid_out(5, 7, no_fragment), land(5, 1));

        // A back turn while awaiting cancels out to the spot it came from.
        let mut nav = on(15, &[(4, 3)], spot(4, 2));
        assert_eq!(nav.turn(1), Move::Await { spine_index: 5 });
        assert_eq!(nav.turn(-1), land(4, 2));
        assert_eq!(nav.awaited(), None);
        assert_eq!(nav.laid_out(5, 7, no_fragment), Move::Stay);
        assert_eq!(nav.spot(), Some(spot(4, 2)));

        // Back across two short chapters, one of them not laid out.
        let mut nav = on(15, &[(3, 2), (4, 3)], spot(4, 0));
        assert_eq!(nav.turn(-1), land(3, 1));
        assert_eq!(nav.turn(-1), land(3, 0));
        assert_eq!(nav.turn(-1), Move::Await { spine_index: 2 });
        assert_eq!(nav.turn(-1), Move::Await { spine_index: 2 });
        assert_eq!(nav.laid_out(2, 1, no_fragment), Move::Await { spine_index: 1 });
        assert_eq!(nav.laid_out(1, 4, no_fragment), land(1, 3).with_target(Target::End));

        // The offset carries on through the awaited chapter into a laid-out one.
        let mut nav = on(15, &[(4, 3), (6, 5)], spot(4, 2));
        for _ in 0..4 {
            assert_eq!(nav.turn(1), Move::Await { spine_index: 5 });
        }
        assert_eq!(nav.laid_out(5, 2, no_fragment), land(6, 1));
    }

    // New (#58): the strip ends where the book does, even while a landing is awaited.
    #[test]
    fn no_turn_past_book_ends() {
        let mut nav = on(3, &[(0, 2), (2, 2)], spot(0, 0));
        assert_eq!(nav.turn(-1), Move::Stay);
        assert_eq!(nav.turn(-5), Move::Stay);
        assert_eq!(nav.spot(), Some(spot(0, 0)));

        let mut nav = on(3, &[(0, 2), (2, 2)], spot(2, 1));
        assert_eq!(nav.turn(1), Move::Stay);
        assert_eq!(nav.spot(), Some(spot(2, 1)));

        // Awaiting the last chapter, extra forward turns stop at its last page once its page
        // count is known.
        let mut nav = on(3, &[(1, 2)], spot(1, 1));
        assert_eq!(nav.turn(1), Move::Await { spine_index: 2 });
        for _ in 0..5 {
            nav.turn(1);
        }
        assert_eq!(nav.laid_out(2, 3, no_fragment), land(2, 2));

        // Awaiting the first chapter's end, back turns stop at its first page.
        let mut nav = on(3, &[(1, 2)], spot(1, 0));
        assert_eq!(nav.turn(-1), Move::Await { spine_index: 0 });
        for _ in 0..5 {
            nav.turn(-1);
        }
        assert_eq!(nav.laid_out(0, 3, no_fragment), land(0, 0));
    }

    // New (#58): a ToC jump is a landing like any other. The caller resolves its fragment once
    // the chapter is laid out, and turns made meanwhile add to it.
    #[test]
    fn an_awaited_jump_lands_on_the_fragment_plus_turns() {
        let fragment = Target::Fragment("chap03".to_string());
        let resolve = |target: &Target| match target {
            Target::Fragment(id) if id == "chap03" => 6,
            other => panic!("resolved {other:?}"),
        };

        let mut nav = on(15, &[(1, 3)], spot(1, 0));
        assert_eq!(nav.jump(9, fragment.clone(), resolve), Move::Await { spine_index: 9 });
        assert_eq!(nav.spot(), Some(spot(1, 0)));
        assert_eq!(nav.laid_out(9, 10, resolve), land(9, 6).with_target(fragment.clone()));

        let mut nav = on(15, &[(1, 3)], spot(1, 0));
        nav.jump(9, fragment.clone(), resolve);
        nav.turn(1);
        nav.turn(1);
        nav.turn(-1);
        assert_eq!(nav.laid_out(9, 10, resolve), land(9, 7));

        // Back turns made on top of it can carry it into the previous chapter.
        let mut nav = on(15, &[(1, 3), (8, 4)], spot(1, 0));
        nav.jump(9, fragment.clone(), resolve);
        for _ in 0..8 {
            nav.turn(-1);
        }
        assert_eq!(nav.laid_out(9, 10, resolve), land(8, 2));

        // Into a chapter that's laid out, it lands at once.
        let mut nav = on(15, &[(1, 3), (9, 10)], spot(1, 0));
        assert_eq!(nav.jump(9, fragment.clone(), resolve), land(9, 6).with_target(fragment));
    }

    // Ported from ook-reader's `a_stored_position_seeds_the_chapter_and_a_selector_fragment`:
    // the stored text anchor is the landing, and a spine index past the end (a re-imported
    // book with a shorter spine) opens at the book start instead.
    #[test]
    fn a_stored_position_past_the_spine_opens_at_the_book_start() {
        let anchor: TextAnchor = "0/214:1042".parse().unwrap();
        let stored = |spine_index| {
            Some(Position {
                spine_index,
                anchor: anchor.clone(),
            })
        };

        let nav = Navigator::open(24, stored(8));
        let landing = Awaited {
            spine_index: 8,
            target: Target::Anchor(anchor.clone()),
            offset: 0,
        };
        assert_eq!(nav.awaited(), Some(&landing));
        assert_eq!(nav.spot(), None);

        let book_start = Awaited {
            spine_index: 0,
            target: Target::Start,
            offset: 0,
        };
        assert_eq!(Navigator::open(24, None).awaited(), Some(&book_start));
        assert_eq!(Navigator::open(24, stored(24)).awaited(), Some(&book_start));
    }

    impl Move {
        fn with_target(self, target: Target) -> Move {
            match self {
                Move::Land { spot, .. } => Move::Land {
                    spot,
                    target: Some(target),
                },
                other => other,
            }
        }
    }
}
