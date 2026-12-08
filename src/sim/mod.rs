//! The simulator: flight dynamics (`fdm`), AI pilots and manoeuvres
//! (`pilot`), the world with its fixed-step clock (`world`) and the cameras
//! (`camera`).  None of it touches the ported show; the engine runs one or
//! the other (`sim_mode`).

pub mod camera;
pub mod fdm;
pub mod math;
pub mod pilot;
pub mod world;
