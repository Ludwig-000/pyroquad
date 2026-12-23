use macroquad::audio as au;
use pyo3::{pyclass,pymethods};
use crate::engine::PChannel::PChannel;

use crate::engine::CoreLoop::COMMAND_QUEUE;
use crate::engine::CoreLoop::Command;
use pyo3::prelude::*;
use crate::engine::PArc::PArc;

#[pyclass(from_py_object)]
#[derive(Clone, Debug)]
pub struct Sound {
   audio: PArc<au::Sound>,
}



#[pymethods]
impl Sound {

    /// Load audio file.
    ///
    /// Attempts to automatically detect the format of the source of data.
    /// 
    /// supported filetypes: ".wav", ".mp3"
    #[staticmethod]
    pub fn load_sound(path: String)-> PyResult<Sound>{
        crate::py_abstractions::Loading::Loading::validate_asset_path(&path, false)?;

        let (tx, rx) = PChannel::channel();

        COMMAND_QUEUE.push( Command::LoadSound { path, sender: tx } );

        let sound  = rx.recv()??;
        Ok(Sound{
            audio: sound
        })


    }

    /// Load audio data.
    ///
    /// Attempts to automatically detect the format of the source of data.
    #[staticmethod]
    pub fn load_sound_from_bytes(data: Vec<u8>)-> PyResult<Sound> {

        let (sender, receiver) = PChannel::channel();
        
        COMMAND_QUEUE.push( Command::LoadSoundFromBytes { data, sender} );

        let sound =  receiver.recv()?;
        match sound{
            Ok(s) => { Ok( Sound{audio: s} )  },
            Err(e) => {
                Err(e.into())
            }
        }
 
    }

    #[pyo3(signature = (params = PlaySoundParams::new(false, 1.0)))]
    pub fn play_sound(&self, py: Python<'_>, params: PlaySoundParams){ 
        #[cfg(target_os = "emscripten")]
        if crate::py_abstractions::py_functions::ENGINE_CURRENTLY_ACTIVE
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            let _ = crate::web::register_execution_cleanup(py);
        }
        COMMAND_QUEUE.push( Command::PlaySound { sound: au::Sound::from(self) , params: params.into() }  );
    }

    pub fn play_sound_once(&self, py: Python<'_>){ 
        #[cfg(target_os = "emscripten")]
        if crate::py_abstractions::py_functions::ENGINE_CURRENTLY_ACTIVE
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            let _ = crate::web::register_execution_cleanup(py);
        }
        COMMAND_QUEUE.push( Command::PlaySoundOnce { sound: au::Sound::from(self) } );
    }

    pub fn set_sound_volume(&self, volume: f32){ 
        
        COMMAND_QUEUE.push( Command::SetSoundVolume { sound: au::Sound::from(self) , volume} );
    }

    pub fn stop_sound(&self){ 
        COMMAND_QUEUE.push( Command::StopSound { sound: au::Sound::from(self) } );
    }

}



impl From<au::Sound> for Sound{
    fn from(s: au::Sound) -> Self {
        Sound{ audio: PArc::new(s) }
    }
}


impl From<Sound> for au::Sound{
    fn from(s: Sound) -> Self {
        (*s.audio).clone()
    }
}
impl From<&Sound> for au::Sound {
    fn from(s: &Sound) -> Self {
        (*s.audio).clone()
    }
}


#[pyclass(from_py_object)]
#[derive(Clone, Copy)]
pub struct PlaySoundParams {

    #[pyo3(get, set)]
    pub looped: bool,

    #[pyo3(get, set)]
    pub volume: f32,
}

#[pymethods]
impl PlaySoundParams {

    #[new]
    #[pyo3(signature = ( looped = false, volume = 1.))]
    pub const fn new(looped: bool, volume: f32) -> Self {
        Self { looped, volume }
    }

}


impl From<au::PlaySoundParams> for PlaySoundParams{
    fn from(r: au::PlaySoundParams) -> Self {
        PlaySoundParams { looped: r.looped, volume: r.volume }
    }
}



impl From<PlaySoundParams> for au::PlaySoundParams{
    fn from(r: PlaySoundParams) -> Self {
        au::PlaySoundParams { looped: r.looped, volume: r.volume }
    }
}
