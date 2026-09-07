// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// oaAudioMixer/Core/oaAudioMixer_rs/factory.rs
// Author: Gemini Architect
// Version: 20260413.1400.1
//
// Description: Factory for cross-platform audio manager instantiation. 
// Dispatches to OS-specific backends (Linux, Windows, MacOS).

use crate::audio_mixer::manager::AudioConnectionManager;

#[cfg(target_os = "windows")]
use crate::audio_mixer::windows_backend::WindowsAudioManager;

#[cfg(target_os = "linux")]
use crate::audio_mixer::linux_backend::LinuxAudioManager;

#[cfg(target_os = "macos")]
use crate::audio_mixer::macos_backend::MacosAudioManager;

// The Factory Function
pub fn get_os_manager() -> Box<dyn AudioConnectionManager> {
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsAudioManager::new())
    }
    
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxAudioManager::new())
    }

    #[cfg(target_os = "macos")]
    {
        Box::new(MacosAudioManager::new())
    }
    
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        unimplemented!("Unsupported Operating System!");
    }
}
