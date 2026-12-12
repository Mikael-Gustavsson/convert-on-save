//! Lokal tid för den nattliga avstämningen (`watch.full_reconcile_at`, WP11).
//!
//! Avbilden är `FROM scratch` och saknar tidszonsdatabas, och arbetsytan har ingen
//! datum-crate. Därför tolkas tidszonen som en POSIX TZ-sträng (POSIX.1-2017, avsnitt 8.3),
//! t.ex. `CET-1CEST,M3.5.0,M10.5.0/3` (Sverige) eller `UTC0`. Källor, i ordning:
//!
//! 1. Miljövariabeln `TZ` som POSIX-sträng (fungerar utan filer, rekommenderas i compose).
//! 2. `TZ` som zonnamn (`Europe/Stockholm`, `:Europe/Stockholm`): filen
//!    `${TZDIR:-/usr/share/zoneinfo}/<namn>` läses, och POSIX-strängen i slutet av en
//!    TZif-fil (version 2+) används. Kräver att zoneinfo monteras (Linux-värd).
//! 3. Utan `TZ`: `/etc/localtime` på samma sätt (montera `/etc/localtime:ro`).
//! 4. Annars UTC (med en varning i loggen).
//!
//! Regeln i TZif-filens slut gäller nutida och framtida tider, vilket är allt vi behöver.

use std::time::{Duration, SystemTime};

/// En regel för när sommartid börjar eller slutar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// `Mm.w.d`: veckodag `d` (0 = söndag) i vecka `w` (5 = sista) av månad `m`.
    Month { m: u32, w: u32, d: u32 },
    /// `Jn`: dag 1–365, skottdagen räknas aldrig.
    Julian1(u32),
    /// `n`: dag 0–365, skottdagen räknas.
    Julian0(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Dst {
    /// Sekunder öster om UTC under sommartid.
    offset: i64,
    start: Rule,
    /// Sekunder efter lokal midnatt (normaltid).
    start_time: i64,
    end: Rule,
    /// Sekunder efter lokal midnatt (sommartid).
    end_time: i64,
}

/// En tidszon enligt en POSIX TZ-sträng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeZone {
    /// Sekunder öster om UTC (normaltid).
    std_offset: i64,
    dst: Option<Dst>,
    /// Var zonen kom ifrån (för loggen).
    pub description: String,
}

impl TimeZone {
    /// UTC.
    pub fn utc() -> Self {
        Self {
            std_offset: 0,
            dst: None,
            description: "UTC".to_owned(),
        }
    }

    /// Tolkar en POSIX TZ-sträng. `UTC` och `GMT` utan förskjutning godtas.
    pub fn parse_posix(s: &str) -> Option<Self> {
        let s = s.trim();
        if matches!(s, "UTC" | "GMT" | "Z") {
            return Some(Self {
                description: s.to_owned(),
                ..Self::utc()
            });
        }
        let mut p = Parser {
            s: s.as_bytes(),
            i: 0,
        };
        p.name()?;
        let std_offset = -p.offset()?;
        if p.done() {
            return Some(Self {
                std_offset,
                dst: None,
                description: s.to_owned(),
            });
        }
        p.name()?;
        let offset = if p.peek().is_some_and(|c| c != b',') {
            -p.offset()?
        } else {
            std_offset + 3600
        };
        let (start, start_time, end, end_time) = if p.done() {
            // POSIX lämnar standardregeln öppen; som glibc: USA:s regler.
            (
                Rule::Month { m: 3, w: 2, d: 0 },
                7200,
                Rule::Month { m: 11, w: 1, d: 0 },
                7200,
            )
        } else {
            p.expect(b',')?;
            let start = p.rule()?;
            let start_time = p.opt_time()?;
            p.expect(b',')?;
            let end = p.rule()?;
            let end_time = p.opt_time()?;
            (start, start_time, end, end_time)
        };
        if !p.done() {
            return None;
        }
        Some(Self {
            std_offset,
            dst: Some(Dst {
                offset,
                start,
                start_time,
                end,
                end_time,
            }),
            description: s.to_owned(),
        })
    }

    /// POSIX-strängen i slutet av en TZif-fil (version 2 eller senare).
    pub fn from_tzif(bytes: &[u8]) -> Option<Self> {
        if !bytes.starts_with(b"TZif") || bytes.get(4).is_none_or(|v| *v < b'2') {
            return None;
        }
        let text = bytes.strip_suffix(b"\n")?;
        let start = text.iter().rposition(|b| *b == b'\n')? + 1;
        let footer = std::str::from_utf8(&text[start..]).ok()?;
        Self::parse_posix(footer)
    }

    /// Tidszonen enligt `TZ` (se modulens dokumentation), med varning vid reserv.
    pub fn from_env() -> Self {
        let tz = std::env::var("TZ").ok().filter(|v| !v.trim().is_empty());
        let tzdir = std::env::var("TZDIR").unwrap_or_else(|_| "/usr/share/zoneinfo".to_owned());
        Self::resolve(tz.as_deref(), &tzdir, |p| std::fs::read(p).ok())
    }

    /// Som [`TimeZone::from_env`] med egen miljö och filläsning (tester).
    pub fn resolve(tz: Option<&str>, tzdir: &str, read: impl Fn(&str) -> Option<Vec<u8>>) -> Self {
        let from_file = |path: &str, what: &str| {
            read(path).and_then(|b| Self::from_tzif(&b)).map(|z| Self {
                description: format!("{what} ({})", z.description),
                ..z
            })
        };
        let found = match tz {
            Some(v) => {
                let name = v.strip_prefix(':').unwrap_or(v);
                let posix = (!v.starts_with(':'))
                    .then(|| Self::parse_posix(v))
                    .flatten();
                posix.or_else(|| {
                    (!name.contains(".."))
                        .then(|| from_file(&format!("{tzdir}/{name}"), &format!("TZ={name}")))?
                })
            }
            None => from_file("/etc/localtime", "/etc/localtime"),
        };
        found.unwrap_or_else(|| {
            tracing::warn!(
                tz,
                "time zone not found (set TZ to a POSIX string such as CET-1CEST,M3.5.0,M10.5.0/3); using UTC"
            );
            Self::utc()
        })
    }

    /// Förskjutningen i sekunder öster om UTC vid tidpunkten `utc` (sekunder sedan 1970).
    pub fn offset_at(&self, utc: i64) -> i64 {
        let Some(d) = &self.dst else {
            return self.std_offset;
        };
        let (year, _, _) = civil_from_days((utc + self.std_offset).div_euclid(86_400));
        let start = rule_day(year, d.start) * 86_400 + d.start_time - self.std_offset;
        let end = rule_day(year, d.end) * 86_400 + d.end_time - d.offset;
        let in_dst = if start < end {
            start <= utc && utc < end
        } else {
            !(end <= utc && utc < start)
        };
        if in_dst { d.offset } else { self.std_offset }
    }

    /// Nästa tidpunkt efter `now` då den lokala klockan visar `hour:minute`. Finns tiden
    /// inte en dag (sommartidens början) används normaltidens tolkning; finns den två
    /// gånger (sommartidens slut) den första.
    pub fn next_daily(&self, now: SystemTime, hour: u32, minute: u32) -> SystemTime {
        let now_s = unix_secs(now);
        let day0 = (now_s + self.offset_at(now_s)).div_euclid(86_400);
        let tod = i64::from(hour) * 3600 + i64::from(minute) * 60;
        let mut offsets = vec![self.std_offset];
        if let Some(d) = &self.dst {
            offsets.push(d.offset);
        }
        for day in day0 - 1..=day0 + 2 {
            let local = day * 86_400 + tod;
            let utc = offsets
                .iter()
                .map(|o| local - o)
                .filter(|u| self.offset_at(*u) == local - u)
                .min()
                .unwrap_or(local - self.std_offset);
            if utc > now_s {
                return from_unix(utc);
            }
        }
        // Når inte hit (dag0 + 2 ligger alltid efter nu).
        now + Duration::from_secs(86_400)
    }
}

/// Sekunder sedan 1970 (negativa före).
pub fn unix_secs(t: SystemTime) -> i64 {
    match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_secs()).unwrap_or(i64::MAX),
    }
}

fn from_unix(s: i64) -> SystemTime {
    if s >= 0 {
        SystemTime::UNIX_EPOCH + Duration::from_secs(s.unsigned_abs())
    } else {
        SystemTime::UNIX_EPOCH - Duration::from_secs(s.unsigned_abs())
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }
    fn expect(&mut self, c: u8) -> Option<()> {
        (self.peek() == Some(c)).then(|| self.i += 1)
    }
    fn name(&mut self) -> Option<()> {
        if self.peek() == Some(b'<') {
            let end = self.s[self.i..].iter().position(|c| *c == b'>')?;
            self.i += end + 1;
            return (end > 1).then_some(());
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        (self.i - start >= 3).then_some(())
    }
    fn number(&mut self) -> Option<i64> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()?
            .parse()
            .ok()
    }
    /// `[+-]hh[:mm[:ss]]` i sekunder (tecknet som skrivet).
    fn offset(&mut self) -> Option<i64> {
        let sign = match self.peek() {
            Some(b'-') => {
                self.i += 1;
                -1
            }
            Some(b'+') => {
                self.i += 1;
                1
            }
            _ => 1,
        };
        let h = self.number()?;
        let mut secs = h * 3600;
        if self.peek() == Some(b':') {
            self.i += 1;
            secs += self.number()? * 60;
            if self.peek() == Some(b':') {
                self.i += 1;
                secs += self.number()?;
            }
        }
        (h <= 167).then_some(sign * secs)
    }
    fn opt_time(&mut self) -> Option<i64> {
        if self.peek() == Some(b'/') {
            self.i += 1;
            self.offset()
        } else {
            Some(7200)
        }
    }
    fn rule(&mut self) -> Option<Rule> {
        match self.peek()? {
            b'M' => {
                self.i += 1;
                let m = u32::try_from(self.number()?).ok()?;
                self.expect(b'.')?;
                let w = u32::try_from(self.number()?).ok()?;
                self.expect(b'.')?;
                let d = u32::try_from(self.number()?).ok()?;
                ((1..=12).contains(&m) && (1..=5).contains(&w) && d <= 6).then_some(Rule::Month {
                    m,
                    w,
                    d,
                })
            }
            b'J' => {
                self.i += 1;
                let n = u32::try_from(self.number()?).ok()?;
                (1..=365).contains(&n).then_some(Rule::Julian1(n))
            }
            _ => {
                let n = u32::try_from(self.number()?).ok()?;
                (n <= 365).then_some(Rule::Julian0(n))
            }
        }
    }
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Dagar sedan 1970-01-01 för ett datum (Howard Hinnants algoritm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Datum för dagar sedan 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Dagen (sedan 1970) då regeln inträffar år `y`.
fn rule_day(y: i64, rule: Rule) -> i64 {
    let jan1 = days_from_civil(y, 1, 1);
    match rule {
        Rule::Julian0(n) => jan1 + i64::from(n),
        Rule::Julian1(n) => {
            let extra = i64::from(is_leap(y) && n >= 60);
            jan1 + i64::from(n) - 1 + extra
        }
        Rule::Month { m, w, d } => {
            let first = days_from_civil(y, m, 1);
            let dow1 = (first + 4).rem_euclid(7) as u32; // 1970-01-01 var en torsdag
            let mut day = 1 + (d + 7 - dow1) % 7 + 7 * (w - 1);
            while day > days_in_month(y, m) {
                day -= 7;
            }
            first + i64::from(day) - 1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    fn at(y: i64, m: u32, d: u32, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600 + min * 60
    }

    fn secs(t: SystemTime) -> i64 {
        unix_secs(t)
    }

    #[test]
    fn wp11_civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2026, 12, 11), 20_798);
        for z in [-1000, 0, 59, 10_000, 20_798, 100_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        // Sista söndagen i mars och oktober 2026: 29 mars och 25 oktober.
        assert_eq!(
            rule_day(2026, Rule::Month { m: 3, w: 5, d: 0 }),
            days_from_civil(2026, 3, 29)
        );
        assert_eq!(
            rule_day(2026, Rule::Month { m: 10, w: 5, d: 0 }),
            days_from_civil(2026, 10, 25)
        );
        assert_eq!(
            rule_day(2024, Rule::Julian1(60)),
            days_from_civil(2024, 3, 1)
        );
        assert_eq!(
            rule_day(2024, Rule::Julian0(59)),
            days_from_civil(2024, 2, 29)
        );
    }

    #[test]
    fn wp11_posix_tz_offsets() {
        let tz = TimeZone::parse_posix(SE).unwrap();
        assert_eq!(tz.offset_at(at(2026, 12, 11, 12, 0)), 3600, "winter");
        assert_eq!(tz.offset_at(at(2026, 7, 1, 12, 0)), 7200, "summer");
        // Övergångarna 01:00 UTC.
        assert_eq!(tz.offset_at(at(2026, 3, 29, 0, 59)), 3600);
        assert_eq!(tz.offset_at(at(2026, 3, 29, 1, 0)), 7200);
        assert_eq!(tz.offset_at(at(2026, 10, 25, 0, 59)), 7200);
        assert_eq!(tz.offset_at(at(2026, 10, 25, 1, 0)), 3600);
        // Södra halvklotet: sommartid över nyår.
        let au = TimeZone::parse_posix("AEST-10AEDT,M10.1.0,M4.1.0/3").unwrap();
        assert_eq!(au.offset_at(at(2026, 1, 15, 0, 0)), 11 * 3600);
        assert_eq!(au.offset_at(at(2026, 7, 15, 0, 0)), 10 * 3600);
        for ok in ["UTC0", "UTC", "<+0530>-5:30", "EST5EDT", "IST-5:30"] {
            assert!(TimeZone::parse_posix(ok).is_some(), "{ok}");
        }
        assert_eq!(
            TimeZone::parse_posix("<+0530>-5:30").unwrap().offset_at(0),
            5 * 3600 + 1800
        );
        for bad in [
            "",
            "Europe/Stockholm",
            "CET",
            "CET-1CEST,M13.1.0,M10.5.0",
            "C-1",
        ] {
            assert!(TimeZone::parse_posix(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn wp11_next_daily_schedule() {
        let tz = TimeZone::parse_posix(SE).unwrap();
        // 11 december 12:00 lokal (11:00 UTC) → 12 december 03:00 lokal = 02:00 UTC.
        let now = from_unix(at(2026, 12, 11, 11, 0));
        assert_eq!(secs(tz.next_daily(now, 3, 0)), at(2026, 12, 12, 2, 0));
        // Strax före 03:00 lokal samma natt.
        let now = from_unix(at(2026, 12, 12, 1, 59));
        assert_eq!(secs(tz.next_daily(now, 3, 0)), at(2026, 12, 12, 2, 0));
        // Exakt då: nästa dag.
        let now = from_unix(at(2026, 12, 12, 2, 0));
        assert_eq!(secs(tz.next_daily(now, 3, 0)), at(2026, 12, 13, 2, 0));
        // Sommar: 03:00 CEST = 01:00 UTC.
        let now = from_unix(at(2026, 7, 1, 12, 0));
        assert_eq!(secs(tz.next_daily(now, 3, 0)), at(2026, 7, 2, 1, 0));
        // 02:30 finns inte 29 mars (02:00 → 03:00): normaltidens tolkning, 01:30 UTC.
        let now = from_unix(at(2026, 3, 28, 12, 0));
        assert_eq!(secs(tz.next_daily(now, 2, 30)), at(2026, 3, 29, 1, 30));
        // 02:30 finns två gånger 25 oktober: den första (CEST, 00:30 UTC).
        let now = from_unix(at(2026, 10, 24, 12, 0));
        assert_eq!(secs(tz.next_daily(now, 2, 30)), at(2026, 10, 25, 0, 30));
        // UTC.
        let utc = TimeZone::utc();
        let now = from_unix(at(2026, 12, 11, 4, 0));
        assert_eq!(secs(utc.next_daily(now, 3, 0)), at(2026, 12, 12, 3, 0));
    }

    #[test]
    fn wp11_tz_resolution() {
        let mut tzif = b"TZif2".to_vec();
        tzif.extend_from_slice(&[0; 40]);
        tzif.extend_from_slice(b"\nCET-1CEST,M3.5.0,M10.5.0/3\n");
        let read =
            |p: &str| (p == "/zi/Europe/Stockholm" || p == "/etc/localtime").then(|| tzif.clone());
        let z = TimeZone::resolve(Some(SE), "/zi", read);
        assert_eq!(z.description, SE);
        let z = TimeZone::resolve(Some("Europe/Stockholm"), "/zi", read);
        assert_eq!(z.offset_at(at(2026, 7, 1, 0, 0)), 7200);
        assert!(z.description.contains("Europe/Stockholm"));
        let z = TimeZone::resolve(Some(":Europe/Stockholm"), "/zi", read);
        assert_eq!(z.offset_at(at(2026, 1, 1, 0, 0)), 3600);
        let z = TimeZone::resolve(None, "/zi", read);
        assert!(z.description.contains("/etc/localtime"));
        let z = TimeZone::resolve(Some("Mars/Olympus"), "/zi", read);
        assert_eq!(z, TimeZone::utc());
        assert!(TimeZone::from_tzif(b"TZif\0junk\nUTC0\n").is_none(), "v1");
    }
}
