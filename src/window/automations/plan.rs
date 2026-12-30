//! Where everything on a card lies. Rows have fixed heights, so what is under the pointer and where
//! a step would land can be told without asking what was drawn.

use crate::automations::{Automation, Step, When};
#[cfg(test)]
use crate::automations::Ask;

/// A step's number in its list, then for one inside another the part and its number there.
pub type Place = Vec<usize>;

pub const WIDTH: f32 = 292.0;
pub const HEAD: f32 = 57.0;
pub const ROW: f32 = 36.0;
/// Around a list of steps.
pub const PAD: f32 = 6.0;
/// A list without steps, which says what to do with it.
pub const EMPTY: f32 = 36.0;
/// The first row of a step that has others inside, what lies between its parts, and what is under them.
pub const GROUP: f32 = 38.0;
pub const ELSE: f32 = 30.0;
pub const END: f32 = 9.0;
/// Above and below such a step.
pub const GAP: f32 = 3.0;
pub const FOOT: f32 = 38.0;

pub fn list_height(list: &[Step]) -> f32 {
    if list.is_empty() { EMPTY } else { list.iter().map(step_height).sum() }
}

/// The rows for what else a step asks.
fn asked(s: &Step) -> f32 {
    s.ask().map_or(0.0, |a| a.also.len() as f32 * ROW)
}

pub fn step_height(s: &Step) -> f32 {
    let parts = s.parts();
    if parts.is_empty() {
        return ROW + asked(s);
    }
    GAP * 2.0 + GROUP + asked(s) + END + ELSE * (parts.len() - 1) as f32 + parts.iter().map(|p| list_height(p)).sum::<f32>()
}

/// It has a last row that says when its steps are undone, when there is something to undo.
pub fn has_foot(a: &Automation) -> bool {
    a.when.as_ref().is_some_and(When::lasts) && a.steps.iter().any(Step::undone)
}

pub fn card_height(a: &Automation) -> f32 {
    let around = if a.when.is_some() { HEAD } else { 0.0 } + if has_foot(a) { FOOT } else { 0.0 };
    around + PAD * 2.0 + list_height(&a.steps)
}

#[derive(Debug, PartialEq)]
pub enum Hit {
    Step(Place),
    /// The card itself.
    Card,
}

/// What is `y` below a card's top.
pub fn hit(a: &Automation, y: f32) -> Hit {
    fn inside(list: &[Step], mut y: f32) -> Option<Place> {
        for (i, s) in list.iter().enumerate() {
            let height = step_height(s);
            if y < 0.0 {
                return None;
            }
            if y < height {
                let mut part_y = y - GAP - GROUP - asked(s);
                for (n, part) in s.parts().into_iter().enumerate() {
                    if let Some(place) = inside(part, part_y) {
                        return Some([vec![i, n], place].concat());
                    }
                    part_y -= list_height(part) + ELSE;
                }
                return Some(vec![i]);
            }
            y -= height;
        }
        None
    }
    let top = PAD + if a.when.is_some() { HEAD } else { 0.0 };
    inside(&a.steps, y - top).map_or(Hit::Card, Hit::Step)
}

/// Where a step lands when it is let go `y` below a card's top.
pub fn landing(a: &Automation, y: f32) -> Place {
    fn inside(list: &[Step], mut y: f32) -> Place {
        for (i, s) in list.iter().enumerate() {
            let height = step_height(s);
            let parts = s.parts();
            if y < height {
                if parts.is_empty() {
                    return vec![i + usize::from(y > height / 2.0)];
                }
                if y < GAP + (GROUP + asked(s)) / 2.0 {
                    return vec![i];
                }
                let mut part_y = y - GAP - GROUP - asked(s);
                let last = parts.len() - 1;
                for (n, part) in parts.into_iter().enumerate() {
                    let tall = list_height(part);
                    // The row between two parts goes to the nearer one.
                    if part_y < tall + if n < last { ELSE / 2.0 } else { 0.0 } {
                        return [vec![i, n], inside(part, part_y)].concat();
                    }
                    part_y -= tall + ELSE;
                }
                return vec![i + 1];
            }
            y -= height;
        }
        vec![list.len()]
    }
    inside(&a.steps, y - PAD - if a.when.is_some() { HEAD } else { 0.0 })
}

/// The list a place is in.
fn list_of<'a>(steps: &'a mut Vec<Step>, place: &[usize]) -> Option<&'a mut Vec<Step>> {
    match place {
        [_] => Some(steps),
        [i, part, rest @ ..] => list_of(steps.get_mut(*i)?.part_mut(*part)?, rest),
        [] => None,
    }
}

pub fn step<'a>(steps: &'a [Step], place: &[usize]) -> Option<&'a Step> {
    match place {
        [i] => steps.get(*i),
        [i, part, rest @ ..] => step(steps.get(*i)?.parts().get(*part)?, rest),
        [] => None,
    }
}

pub fn step_mut<'a>(steps: &'a mut Vec<Step>, place: &[usize]) -> Option<&'a mut Step> {
    list_of(steps, place)?.get_mut(*place.last()?)
}

pub fn take(steps: &mut Vec<Step>, place: &[usize]) -> Option<Step> {
    let list = list_of(steps, place)?;
    let i = *place.last()?;
    (i < list.len()).then(|| list.remove(i))
}

pub fn put(steps: &mut Vec<Step>, place: &[usize], step: Step) {
    if let (Some(list), Some(&i)) = (list_of(steps, place), place.last()) {
        list.insert(i.min(list.len()), step);
    }
}

/// A free spot for a new card this tall, as near to `from` as there is.
pub fn free_spot(list: &[Automation], from: [f32; 2], width: f32, height: f32) -> [f32; 2] {
    let taken = |x: f32, y: f32| list.iter().any(|a| x < a.at[0] + WIDTH + 12.0 && a.at[0] < x + WIDTH + 12.0 && y < a.at[1] + card_height(a) + 12.0 && a.at[1] < y + height + 12.0);
    let columns = ((width - 12.0) / (WIDTH + 16.0)).floor().max(1.0) as usize;
    let spots = (0..200).flat_map(|row| (0..columns).map(move |c| [from[0] + 16.0 + c as f32 * (WIDTH + 16.0), from[1] + 16.0 + row as f32 * 20.0]));
    // The first column that is free the highest.
    spots.into_iter().find(|[x, y]| !taken(*x, *y)).unwrap_or(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when() -> When {
        When::Charging { device: None }
    }

    fn wait(seconds: u32) -> Step {
        Step::Wait { seconds }
    }

    fn card(steps: Vec<Step>) -> Automation {
        Automation { id: 1, on: true, at: [0.0; 2], when: Some(when()), back: None, steps }
    }

    #[test]
    fn what_is_under_the_pointer_and_where_a_step_lands() {
        let both = Step::If { ask: Ask::one(when()), then: vec![wait(1), wait(2)], other: Some(vec![]) };
        let a = card(vec![wait(0), both, wait(3)]);
        let top = HEAD + PAD;
        let then = top + ROW + GAP + GROUP;
        let other = then + ROW * 2.0 + ELSE;
        for (y, want) in [(10.0, Hit::Card), (top + 1.0, Hit::Step(vec![0])), (then - 5.0, Hit::Step(vec![1])), (then + ROW + 1.0, Hit::Step(vec![1, 0, 1])), (other - 5.0, Hit::Step(vec![1])), (other + 5.0, Hit::Step(vec![1])), (other + EMPTY + END + GAP + 5.0, Hit::Step(vec![2])), (card_height(&a) - 1.0, Hit::Card)] {
            assert_eq!(hit(&a, y), want, "{y}");
        }
        for (y, want) in [(0.0, vec![0]), (top + 30.0, vec![1]), (then - GROUP + 2.0, vec![1]), (then - 5.0, vec![1, 0, 0]), (then + ROW + 30.0, vec![1, 0, 2]), (other + 3.0, vec![1, 1, 0]), (other + EMPTY + 4.0, vec![2]), (9999.0, vec![3])] {
            assert_eq!(landing(&a, y), want, "{y}");
        }
        // One more thing asked moves what is inside down by a row.
        let mut more = a.clone();
        more.steps[1].ask_mut().unwrap().also.push(when());
        assert_eq!(card_height(&more), card_height(&a) + ROW);
        assert_eq!((hit(&more, then + 5.0), hit(&more, then + ROW + 5.0)), (Hit::Step(vec![1]), Hit::Step(vec![1, 0, 0])));
        assert_eq!(landing(&more, then + ROW + 3.0), [1, 0, 0]);
    }

    #[test]
    fn a_step_is_taken_out_and_put_back_anywhere() {
        let mut a = card(vec![wait(0), Step::If { ask: Ask::one(when()), then: vec![wait(1)], other: None }]);
        let before = a.clone();
        let taken = take(&mut a.steps, &[1, 0, 0]).unwrap();
        assert_eq!(taken, wait(1));
        assert_eq!(step(&a.steps, &[1]).unwrap().parts()[0].len(), 0);
        put(&mut a.steps, &[1, 0, 0], taken);
        assert_eq!(a, before);
        assert!(take(&mut a.steps, &[1, 1, 0]).is_none(), "there is no such part");
    }

    #[test]
    fn a_new_card_lies_on_nothing_else() {
        let mut list = vec![card(vec![])];
        list[0].at = [16.0, 16.0];
        let second = free_spot(&list, [0.0; 2], 700.0, 100.0);
        assert_eq!(second, [16.0 + WIDTH + 16.0, 16.0]);
        list.push(Automation { at: second, ..card(vec![]) });
        let third = free_spot(&list, [0.0; 2], 700.0, 100.0);
        assert!(third[1] >= 16.0 + card_height(&list[0]) + 12.0);
    }
}
