use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::System::SystemInformation::*;

pub struct SystemResourceMonitor {
    last_system_time: u64,
    last_process_time: u64,
    num_processors: u32,
}

impl SystemResourceMonitor {
    pub fn new() -> Self {
        unsafe {
            let mut sys_info: SYSTEM_INFO = std::mem::zeroed();
            GetSystemInfo(&mut sys_info);
            let num_procs = sys_info.dwNumberOfProcessors.max(1);

            let mut monitor = Self {
                last_system_time: 0,
                last_process_time: 0,
                num_processors: num_procs,
            };
            monitor.sample_cpu(); // seed initial sample
            monitor
        }
    }

    /// Gets current process working set memory in bytes
    pub fn get_working_set_bytes(&self) -> usize {
        unsafe {
            let handle = GetCurrentProcess();
            let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;

            if GetProcessMemoryInfo(
                handle,
                &mut pmc,
                std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ) != 0
            {
                pmc.WorkingSetSize
            } else {
                0
            }
        }
    }

    /// Calculates CPU % used by this process since last sample
    pub fn sample_cpu(&mut self) -> f32 {
        unsafe {
            let handle = GetCurrentProcess();
            let mut creation_time: FILETIME = std::mem::zeroed();
            let mut exit_time: FILETIME = std::mem::zeroed();
            let mut kernel_time: FILETIME = std::mem::zeroed();
            let mut user_time: FILETIME = std::mem::zeroed();

            if GetProcessTimes(
                handle,
                &mut creation_time,
                &mut exit_time,
                &mut kernel_time,
                &mut user_time,
            ) == 0
            {
                return 0.0;
            }

            let proc_kernel = filetime_to_u64(&kernel_time);
            let proc_user = filetime_to_u64(&user_time);
            let current_proc_time = proc_kernel + proc_user;

            let mut now_sys: FILETIME = std::mem::zeroed();
            GetSystemTimeAsFileTime(&mut now_sys);
            let current_sys_time = filetime_to_u64(&now_sys);

            if self.last_system_time == 0 {
                self.last_system_time = current_sys_time;
                self.last_process_time = current_proc_time;
                return 0.0;
            }

            let sys_diff = current_sys_time.saturating_sub(self.last_system_time);
            let proc_diff = current_proc_time.saturating_sub(self.last_process_time);

            self.last_system_time = current_sys_time;
            self.last_process_time = current_proc_time;

            if sys_diff == 0 {
                return 0.0;
            }

            let cpu_pct = ((proc_diff as f64) / (sys_diff as f64)) / (self.num_processors as f64) * 100.0;
            cpu_pct as f32
        }
    }
}

#[inline(always)]
fn filetime_to_u64(ft: &FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}
