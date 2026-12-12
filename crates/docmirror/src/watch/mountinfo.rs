//! Filsystemstypen under `SRC` ur `/proc/self/mountinfo` (WP11.3).
//!
//! inotify ger bara händelser för ändringar som görs genom den lokala kärnan. Enligt
//! utredningen (`docs/utredning-bevakning.md`, avsnitt 3.1–3.2) fungerar det på lokala
//! Linux-filsystem (ext4, xfs, btrfs, tmpfs, overlay), men inte för Windows-sökvägar i
//! Docker Desktop (`9p`/drvfs: inga händelser från Windows och inga i underkataloger),
//! virtiofs/fuse (Docker Desktop på macOS), eller nätverksdiskar (cifs/smb3, nfs), där
//! andra klienters ändringar aldrig syns. Ren standardbiblioteks-kod, ingen `unsafe`.
//!
//! Format (proc(5)): `id parent major:minor root mountpoint options [optional…] - fstype
//! source superoptions`. Mellanslag, tabb, radbrytning och `\` i sökvägar är kodade som
//! `\040`, `\011`, `\012` och `\134`.

use std::path::{Path, PathBuf};

/// En monteringspunkt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// Monteringspunkten (avkodad).
    pub mount_point: PathBuf,
    /// Filsystemstypen, t.ex. `ext4`, `9p`, `fuse.grpcfuse`.
    pub fstype: String,
    /// Källan, t.ex. `/dev/sdd` eller `//server/share`.
    pub source: String,
}

/// Om inotify ger händelser på filsystemet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InotifySupport {
    /// Lokalt Linux-filsystem: händelser för alla lokala ändringar.
    Yes,
    /// Nätverks-, 9p- eller fuse-filsystem: händelser saknas eller är ofullständiga.
    No,
    /// Okänd typ: `auto` väljer polling.
    Unknown,
}

/// Lokala filsystem där inotify fungerar (mätt eller enligt inotify(7)).
const SUPPORTED: &[&str] = &[
    "ext2", "ext3", "ext4", "xfs", "btrfs", "tmpfs", "overlay", "zfs", "f2fs", "jfs", "reiserfs",
    "bcachefs", "ramfs",
];

/// Filsystem utan (fullständiga) händelser.
const UNSUPPORTED: &[&str] = &[
    "9p",
    "drvfs",
    "virtiofs",
    "cifs",
    "smb3",
    "smbfs",
    "nfs",
    "nfs4",
    "fuse",
    "fuseblk",
    "vboxsf",
    "prl_fs",
    "vmhgfs",
    "afs",
    "ceph",
    "glusterfs",
    "lustre",
    "gpfs",
];

/// Avgör stödet för en filsystemstyp.
pub fn support_for(fstype: &str) -> InotifySupport {
    let base = fstype.split('.').next().unwrap_or(fstype);
    if SUPPORTED.contains(&fstype) {
        InotifySupport::Yes
    } else if UNSUPPORTED.contains(&fstype) || UNSUPPORTED.contains(&base) {
        InotifySupport::No
    } else {
        InotifySupport::Unknown
    }
}

/// Avkodar `\NNN` (oktalt) i ett fält.
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let v = u32::from(bytes[i + 1] - b'0') * 64
                + u32::from(bytes[i + 2] - b'0') * 8
                + u32::from(bytes[i + 3] - b'0');
            out.push(u8::try_from(v).unwrap_or(b'?'));
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Tolkar en rad; `None` för en trasig rad.
pub fn parse_line(line: &str) -> Option<Mount> {
    let (left, right) = line.split_once(" - ")?;
    let mount_point = left.split(' ').nth(4)?;
    let mut r = right.split(' ');
    let fstype = r.next()?;
    let source = r.next().unwrap_or_default();
    Some(Mount {
        mount_point: PathBuf::from(unescape(mount_point)),
        fstype: fstype.to_owned(),
        source: unescape(source),
    })
}

/// Tolkar hela filen (trasiga rader hoppas över).
pub fn parse(text: &str) -> Vec<Mount> {
    text.lines().filter_map(parse_line).collect()
}

/// Monteringen som `path` (absolut, helst kanonisk) ligger på: den längsta
/// monteringspunkten som är en förfader; vid lika långa vinner den sista (senast
/// monterad, överst).
pub fn mount_for<'a>(mounts: &'a [Mount], path: &Path) -> Option<&'a Mount> {
    let mut best: Option<&Mount> = None;
    for m in mounts {
        if path.starts_with(&m.mount_point)
            && best.is_none_or(|b| {
                m.mount_point.components().count() >= b.mount_point.components().count()
            })
        {
            best = Some(m);
        }
    }
    best
}

/// Läser `/proc/self/mountinfo` och ger monteringen för `path` (kanoniseras först).
/// `None` om filen saknas (inte Linux) eller inget matchar.
pub fn detect(path: &Path) -> Option<Mount> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let mounts = parse(&text);
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    mount_for(&mounts, &canon).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verkliga rader (förkortade id:n), bl.a. från Docker Desktop (WSL2) i utredningen.
    const FIXTURE: &str = "\
1100 1050 0:300 / / rw,relatime master:1 - overlay overlay rw,lowerdir=/var/lib/docker/overlay2/l/A:/var/lib/docker/overlay2/l/B,upperdir=/x/diff,workdir=/x/work
1101 1100 0:302 / /proc rw,nosuid,nodev,noexec,relatime - proc proc rw
1102 1100 0:79 / /src ro,noatime - 9p drvfs ro,dirsync,aname=drvfs;path=D:\\;uid=0;gid=0;symlinkroot=/mnt/,cache=5,access=client,msize=65536,trans=fd,rfd=4,wfd=4
1103 1100 8:48 /docker/volumes/wt-vol/_data /vol rw,relatime - ext4 /dev/sdd rw,discard,errors=remount-ro,data=ordered
1104 1100 0:45 / /mac ro,relatime - virtiofs mount0 rw
1105 1100 0:46 / /share rw,relatime - cifs //filserver/projekt rw,vers=3.1.1,cache=strict,username=svc,uid=0
1106 1100 0:47 / /nfs rw,relatime - nfs4 nas:/export/projekt rw,vers=4.2,rsize=1048576
1107 1100 0:48 / /tmp/work\\040dir rw,nosuid - tmpfs tmpfs rw,size=65536k
1108 1100 0:49 / /fuse rw - fuse.grpcfuse grpcfuse rw
1109 1102 8:48 / /src/sub rw - xfs /dev/sdb1 rw
";

    #[test]
    fn wp11_parse_real_mountinfo_lines() {
        let m = parse(FIXTURE);
        assert_eq!(m.len(), 10);
        assert_eq!(m[0].fstype, "overlay");
        assert_eq!(m[2].mount_point, PathBuf::from("/src"));
        assert_eq!(m[2].fstype, "9p");
        assert_eq!(m[2].source, "drvfs");
        assert_eq!(m[3].fstype, "ext4");
        assert_eq!(m[5].source, "//filserver/projekt");
        assert_eq!(
            m[7].mount_point,
            PathBuf::from("/tmp/work dir"),
            "\\040 decoded"
        );
        assert!(parse_line("garbage").is_none());
        assert!(parse_line("1 2 3:4 / /x rw").is_none(), "no separator");
    }

    #[test]
    fn wp11_mount_for_longest_prefix() {
        let m = parse(FIXTURE);
        let at = |p: &str| mount_for(&m, Path::new(p)).unwrap().fstype.clone();
        assert_eq!(at("/src/a/b.pdf"), "9p");
        assert_eq!(at("/src/sub/x"), "xfs");
        assert_eq!(at("/srcx"), "overlay", "component-wise prefix");
        assert_eq!(at("/vol/data"), "ext4");
        assert_eq!(at("/tmp/work dir/f"), "tmpfs");
        assert_eq!(at("/etc"), "overlay");
    }

    #[test]
    fn wp11_inotify_support_by_fstype() {
        for (fs, want) in [
            ("ext4", InotifySupport::Yes),
            ("xfs", InotifySupport::Yes),
            ("btrfs", InotifySupport::Yes),
            ("tmpfs", InotifySupport::Yes),
            ("overlay", InotifySupport::Yes),
            ("9p", InotifySupport::No),
            ("virtiofs", InotifySupport::No),
            ("cifs", InotifySupport::No),
            ("smb3", InotifySupport::No),
            ("nfs4", InotifySupport::No),
            ("fuse.grpcfuse", InotifySupport::No),
            ("fuse.sshfs", InotifySupport::No),
            ("squashfs", InotifySupport::Unknown),
        ] {
            assert_eq!(support_for(fs), want, "{fs}");
        }
    }
}
