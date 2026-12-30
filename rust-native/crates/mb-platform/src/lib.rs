//! 平台层唯一允许 unsafe 的边界：本地时间、DDC/CI、显示模式、CCD 拓扑、托盘/单实例/自启动与任务计划 COM。

pub mod autostart;
pub mod ccd;
pub mod ddc;
pub mod display_mode;
pub mod filelock;
pub mod geometry;
pub mod http;
pub mod paint;
pub mod power;
pub mod process;
pub mod single_instance;
pub mod task_scheduler;
pub mod topology;
pub mod ui;
pub mod winfollow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// ISO 星期：1=周一 … 7=周日
    pub weekday: u8,
}

impl LocalTime {
    pub fn minute_of_day(&self) -> u32 {
        self.hour * 60 + self.minute
    }

    pub fn stamp(&self) -> String {
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(windows)]
mod imp {
    use super::LocalTime;

    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTime);
    }

    pub fn local_now() -> LocalTime {
        let mut st = SystemTime::default();
        // SAFETY: GetLocalTime 只写入调用方提供的 SYSTEMTIME 缓冲区。
        unsafe {
            GetLocalTime(&mut st);
        }
        let weekday = if st.day_of_week == 0 {
            7
        } else {
            st.day_of_week as u8
        };
        LocalTime {
            year: st.year as i32,
            month: st.month as u32,
            day: st.day as u32,
            hour: st.hour as u32,
            minute: st.minute as u32,
            second: st.second as u32,
            weekday,
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::LocalTime;

    fn civil_from_days(z: i64) -> (i32, u32, u32) {
        let z = z + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = (z - era * 146097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        ((y + if m <= 2 { 1 } else { 0 }) as i32, m as u32, d as u32)
    }

    pub fn local_now() -> LocalTime {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86400);
        let rem = secs.rem_euclid(86400);
        let (year, month, day) = civil_from_days(days);
        let weekday = (days.rem_euclid(7) + 4) as u8;
        let weekday = if weekday == 0 { 7 } else { weekday };
        LocalTime {
            year,
            month,
            day,
            hour: (rem / 3600) as u32,
            minute: ((rem % 3600) / 60) as u32,
            second: (rem % 60) as u32,
            weekday,
        }
    }
}

pub fn local_now() -> LocalTime {
    imp::local_now()
}
