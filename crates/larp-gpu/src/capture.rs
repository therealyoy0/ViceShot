pub mod photo {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

    pub struct Shot {
        pub size: [u32; 2],
        pub format: DXGI_FORMAT,
        pub pitch: usize,
        pub rows: Vec<u8>,
        pub hdr_paper_white: Option<f32>,
    }

    impl Shot {
        pub fn png(&self) -> Result<Vec<u8>, String> {
            Err("not in this trial".into())
        }
    }

    pub fn capture_shot(_later: u64) -> Result<Shot, String> {
        Err("not in this trial".into())
    }
}
