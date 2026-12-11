//! Office life (E9): what idle agents do away from their desks.
//!
//! This is only for show. It reads whether an agent is idle and never
//! changes an agent's real state. All times are seconds from one clock the
//! caller owns, so the rules can be tested without waiting.

use std::collections::HashMap;

/// Seconds to walk to a spot when the caller has no better idea. The
/// office view times each trip by the length of its route instead.
pub const WALK: f64 = 1.3;
/// Going back is quicker: work has arrived.
const BACK_PACE: f64 = 0.7;
/// An idle agent leaves after this long (a spread, so they don't go together).
const WAIT: (f64, f64) = (20.0, 60.0);
/// And stays this long.
const STAY: (f64, f64) = (30.0, 90.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Activity {
    Coffee,
    Nap,
    Chat,
    Water,
    Game,
}

impl Activity {
    /// The word on the desk's label while its agent is away.
    pub fn label(self) -> &'static str {
        match self {
            Activity::Coffee => "Coffee",
            Activity::Nap => "Nap",
            Activity::Chat => "Chatting",
            Activity::Water => "Watering",
            Activity::Game => "Gaming",
        }
    }

    /// How many spots the office has for it (a chat is one pair).
    pub fn spots(self) -> u8 {
        match self {
            Activity::Coffee => 2,
            Activity::Nap => 1,
            Activity::Chat => 2,
            Activity::Water => 2,
            Activity::Game => 2,
        }
    }
}

/// A place: an activity and which of its spots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot(pub Activity, pub u8);

/// One agent as the planner sees it.
#[derive(Clone, Debug)]
pub struct Roamer {
    pub id: String,
    /// Idle, at a desk of its own that exists. Anything else calls it back.
    pub idle: bool,
}

#[derive(Clone, Debug)]
struct Trip {
    spot: Spot,
    left: f64,
    /// Seconds for the whole way there.
    walk: f64,
    /// When it should head back on its own.
    until: f64,
    /// Set once it heads back: when, and how far from the desk it was (0–1).
    back: Option<(f64, f32)>,
}

#[derive(Clone, Debug)]
struct Life {
    /// When it became idle at the desk; the wait counts from here.
    since: f64,
    /// Trips so far, to vary the next wait.
    count: u32,
    trip: Option<Trip>,
}

/// Where an away agent is: its spot, how far along the way (0 at the desk,
/// 1 at the spot) and whether it is on the way back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub spot: Spot,
    pub frac: f32,
    pub returning: bool,
    /// It got all the way there this trip (so it has its coffee).
    pub reached: bool,
}

#[derive(Default)]
pub struct Lives {
    map: HashMap<String, Life>,
}

fn hash(id: &str, n: u32, salt: u32) -> u64 {
    // FNV-1a, then a mix; stable between runs.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes().chain(n.to_le_bytes()).chain(salt.to_le_bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    h ^ (h >> 29)
}

fn between(h: u64, (lo, hi): (f64, f64)) -> f64 {
    lo + (hi - lo) * (h % 1000) as f64 / 1000.0
}

fn ease(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 }) as f32
}

impl Trip {
    fn frac(&self, now: f64) -> f32 {
        match self.back {
            Some((at, from)) => from * (1.0 - ease((now - at) / self.back_time(from))),
            None => ease((now - self.left) / self.walk),
        }
    }

    /// The way back from `from` (0–1 of the route): only the part walked.
    fn back_time(&self, from: f32) -> f64 {
        (self.walk * BACK_PACE * from as f64).max(0.05)
    }

    fn over(&self, now: f64) -> bool {
        self.back.is_some_and(|(at, from)| now - at >= self.back_time(from))
    }

    fn call_back(&mut self, now: f64) {
        if self.back.is_none() {
            self.back = Some((now, self.frac(now)));
        }
    }
}

impl Lives {
    /// Moves everyone on to `now`. `allowed` are the activities this office
    /// can offer (the pixel one has no plants). With none, everyone is at
    /// their desk. `walk` says how many seconds agent `id` takes to reach a
    /// spot (the office knows the route; this only keeps time).
    pub fn update(&mut self, now: f64, roamers: &[Roamer], allowed: &[Activity], walk: &dyn Fn(&str, Spot) -> f64) {
        self.map.retain(|id, _| roamers.iter().any(|r| r.id == *id));
        for r in roamers {
            let l = self.map.entry(r.id.clone()).or_insert(Life { since: now, count: 0, trip: None });
            if let Some(t) = &mut l.trip {
                if !r.idle || allowed.is_empty() || now >= t.until {
                    t.call_back(now);
                }
                if t.over(now) {
                    l.trip = None;
                    l.since = now;
                }
            } else if !r.idle {
                l.since = now;
            }
        }
        if allowed.is_empty() {
            return;
        }
        // Who is due to leave, in a fixed order so the result doesn't depend on the map.
        let mut due: Vec<&Roamer> = roamers
            .iter()
            .filter(|r| {
                r.idle && self.map.get(&r.id).is_some_and(|l| l.trip.is_none() && now - l.since >= between(hash(&r.id, l.count, 1), WAIT))
            })
            .collect();
        due.sort_by(|a, b| a.id.cmp(&b.id));
        for r in due {
            // A chat partner may have just been sent along with someone else.
            if self.map[&r.id].trip.is_some() {
                continue;
            }
            self.send(r, now, roamers, allowed, walk);
        }
    }

    fn taken(&self, spot: Spot) -> bool {
        self.map.values().any(|l| l.trip.as_ref().is_some_and(|t| t.spot == spot))
    }

    fn send(&mut self, r: &Roamer, now: f64, roamers: &[Roamer], allowed: &[Activity], walk: &dyn Fn(&str, Spot) -> f64) {
        let n = self.map[&r.id].count;
        let start = (hash(&r.id, n, 2) % allowed.len() as u64) as usize;
        for k in 0..allowed.len() {
            let a = allowed[(start + k) % allowed.len()];
            let free = |s: &Self, i: u8| !s.taken(Spot(a, i));
            if a == Activity::Chat {
                // Two at once: the first free pair of spots, and an idle partner at a desk.
                let partner = roamers.iter().filter(|p| p.id != r.id && p.idle).find(|p| self.map.get(&p.id).is_some_and(|l| l.trip.is_none()));
                let pair = (0..a.spots() / 2).find(|p| free(self, p * 2) && free(self, p * 2 + 1));
                if let (Some(p), Some(pair)) = (partner, pair) {
                    let stay = between(hash(&r.id, n, 3), STAY);
                    for (who, side) in [(r.id.clone(), 0), (p.id.clone(), 1)] {
                        let spot = Spot(a, pair * 2 + side);
                        let w = walk(&who, spot);
                        let l = self.map.get_mut(&who).expect("known roamer");
                        l.count += 1;
                        l.trip = Some(Trip { spot, left: now, walk: w, until: now + w + stay, back: None });
                    }
                    return;
                }
                continue;
            }
            if let Some(i) = (0..a.spots()).find(|i| free(self, *i)) {
                let stay = between(hash(&r.id, n, 3), STAY);
                let spot = Spot(a, i);
                let w = walk(&r.id, spot);
                let l = self.map.get_mut(&r.id).expect("known roamer");
                l.count += 1;
                l.trip = Some(Trip { spot, left: now, walk: w, until: now + w + stay, back: None });
                return;
            }
        }
    }

    /// Where `id` is, when it is not at its desk.
    pub fn pose(&self, id: &str, now: f64) -> Option<Pose> {
        let t = self.map.get(id)?.trip.as_ref()?;
        let frac = t.frac(now);
        let reached = match t.back {
            Some((_, from)) => from >= 1.0,
            None => frac >= 1.0,
        };
        Some(Pose { spot: t.spot, frac, returning: t.back.is_some(), reached })
    }

    /// Whether `id` has reached its spot and is doing the thing.
    pub fn is_doing(&self, id: &str, now: f64) -> bool {
        self.pose(id, now).is_some_and(|p| !p.returning && p.frac >= 1.0)
    }

    /// Whether anyone is away for `activity` (on the way there or back).
    pub fn busy(&self, activity: Activity) -> bool {
        self.map.values().any(|l| l.trip.as_ref().is_some_and(|t| t.spot.0 == activity))
    }

    /// The agents of a chat: its partner at the other side of the pair.
    pub fn partner(&self, id: &str) -> Option<&str> {
        let Spot(a, i) = self.map.get(id)?.trip.as_ref()?.spot;
        if a != Activity::Chat {
            return None;
        }
        let other = Spot(a, i ^ 1);
        self.map.iter().find(|(_, l)| l.trip.as_ref().is_some_and(|t| t.spot == other)).map(|(k, _)| k.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every trip takes the default walk.
    const FIXED: fn(&str, Spot) -> f64 = |_, _| WALK;

    const ALL: [Activity; 5] = [Activity::Coffee, Activity::Nap, Activity::Chat, Activity::Water, Activity::Game];

    fn idle(ids: &[&str]) -> Vec<Roamer> {
        ids.iter().map(|id| Roamer { id: id.to_string(), idle: true }).collect()
    }

    #[test]
    fn nobody_leaves_before_the_wait() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(19.0, &a, &ALL, &FIXED);
        assert!(l.pose("a", 19.0).is_none());
    }

    #[test]
    fn an_idle_agent_leaves_and_walks() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(61.0, &a, &ALL, &FIXED);
        let p = l.pose("a", 61.0).expect("left");
        assert!(!p.returning && p.frac < 0.01);
        let p = l.pose("a", 61.0 + WALK + 0.1).unwrap();
        assert_eq!(p.frac, 1.0);
        assert!(l.is_doing("a", 61.0 + WALK + 0.1));
    }

    #[test]
    fn work_calls_it_back_and_it_ends_at_the_desk() {
        let mut l = Lives::default();
        let mut a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(61.0, &a, &ALL, &FIXED);
        a[0].idle = false;
        let now = 61.0 + WALK + 5.0;
        l.update(now, &a, &ALL, &FIXED);
        let p = l.pose("a", now).unwrap();
        assert!(p.returning && p.frac > 0.99);
        l.update(now + WALK + 0.1, &a, &ALL, &FIXED);
        assert!(l.pose("a", now + WALK + 0.1).is_none());
    }

    #[test]
    fn calling_back_mid_walk_keeps_the_place() {
        let mut l = Lives::default();
        let mut a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(61.0, &a, &ALL, &FIXED);
        a[0].idle = false;
        let mid = 61.0 + WALK / 2.0;
        let before = l.pose("a", mid).unwrap().frac;
        l.update(mid, &a, &ALL, &FIXED);
        let after = l.pose("a", mid).unwrap().frac;
        assert!((before - after).abs() < 0.01, "{before} {after}");
    }

    #[test]
    fn it_comes_back_by_itself_after_its_stay() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(61.0, &a, &ALL, &FIXED);
        l.update(61.0 + WALK + 95.0, &a, &ALL, &FIXED);
        assert!(l.pose("a", 61.0 + WALK + 95.0).unwrap().returning);
    }

    #[test]
    fn a_spot_holds_one_agent() {
        let mut l = Lives::default();
        let a = idle(&["a", "b", "c", "d", "e", "f"]);
        l.update(0.0, &a, &[Activity::Nap], &FIXED);
        l.update(61.0, &a, &[Activity::Nap], &FIXED);
        let away = a.iter().filter(|r| l.pose(&r.id, 61.0).is_some()).count();
        assert_eq!(away, 1);
    }

    #[test]
    fn a_chat_takes_two_and_they_know_each_other() {
        let mut l = Lives::default();
        let a = idle(&["a", "b", "c"]);
        l.update(0.0, &a, &[Activity::Chat], &FIXED);
        l.update(61.0, &a, &[Activity::Chat], &FIXED);
        let away: Vec<&str> = ["a", "b", "c"].into_iter().filter(|id| l.pose(id, 61.0).is_some()).collect();
        assert_eq!(away.len(), 2);
        assert_eq!(l.partner(away[0]), Some(away[1]));
        assert_eq!(l.partner(away[1]), Some(away[0]));
    }

    #[test]
    fn a_lone_agent_does_not_chat() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &[Activity::Chat], &FIXED);
        l.update(61.0, &a, &[Activity::Chat], &FIXED);
        assert!(l.pose("a", 61.0).is_none());
    }

    #[test]
    fn busy_agents_never_leave_and_the_wait_restarts() {
        let mut l = Lives::default();
        let mut a = idle(&["a"]);
        a[0].idle = false;
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(100.0, &a, &ALL, &FIXED);
        assert!(l.pose("a", 100.0).is_none());
        // Idle now: the wait counts from here.
        a[0].idle = true;
        l.update(101.0, &a, &ALL, &FIXED);
        l.update(110.0, &a, &ALL, &FIXED);
        assert!(l.pose("a", 110.0).is_none());
    }

    #[test]
    fn no_activities_means_everyone_stays() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &[], &FIXED);
        l.update(500.0, &a, &[], &FIXED);
        assert!(l.pose("a", 500.0).is_none());
    }

    #[test]
    fn switching_life_off_calls_everyone_back() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(61.0, &a, &ALL, &FIXED);
        l.update(70.0, &a, &[], &FIXED);
        assert!(l.pose("a", 70.0).unwrap().returning);
    }

    #[test]
    fn agents_that_are_gone_are_forgotten() {
        let mut l = Lives::default();
        let a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &FIXED);
        l.update(61.0, &a, &ALL, &FIXED);
        l.update(62.0, &[], &ALL, &FIXED);
        assert!(l.pose("a", 62.0).is_none());
    }

    #[test]
    fn a_longer_route_takes_longer() {
        let far: fn(&str, Spot) -> f64 = |_, _| 4.0;
        let (mut near_l, mut far_l) = (Lives::default(), Lives::default());
        let a = idle(&["a"]);
        for (l, w) in [(&mut near_l, &FIXED), (&mut far_l, &far)] {
            l.update(0.0, &a, &ALL, w);
            l.update(61.0, &a, &ALL, w);
        }
        let t = 61.0 + WALK + 0.1;
        assert_eq!(near_l.pose("a", t).unwrap().frac, 1.0);
        assert!(far_l.pose("a", t).unwrap().frac < 0.9);
        assert!(far_l.is_doing("a", 61.0 + 4.1));
    }

    #[test]
    fn called_back_halfway_it_takes_half_the_way_back() {
        let far: fn(&str, Spot) -> f64 = |_, _| 4.0;
        let mut l = Lives::default();
        let mut a = idle(&["a"]);
        l.update(0.0, &a, &ALL, &far);
        l.update(61.0, &a, &ALL, &far);
        a[0].idle = false;
        // Halfway in time is halfway along (the ease is symmetric).
        l.update(63.0, &a, &ALL, &far);
        let back = 4.0 * 0.7 * 0.5;
        assert!(l.pose("a", 63.0 + back - 0.05).is_some());
        l.update(63.0 + back + 0.01, &a, &ALL, &far);
        assert!(l.pose("a", 63.0 + back + 0.01).is_none());
    }
}
