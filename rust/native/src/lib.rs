#![allow(clippy::missing_safety_doc)]

mod cgroup;
mod misc;
mod starter;

pub use cgroup::shizuku_cgroup_switch;
pub use starter::shizuku_starter_main;
pub use misc::{
    shizuku_copyfile, shizuku_copyfileat, shizuku_fdgets, shizuku_foreach_proc,
    shizuku_get_proc_name, shizuku_is_num, shizuku_memsearch, shizuku_switch_mnt_ns,
    shizuku_trim,
};
