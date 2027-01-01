//! Building a picture: which rooms and things are seen, where their corners lie on the screen, and the lists of faces the drawing goes
//! through afterwards. The lists lie in the game's memory; `owner` tells the renderer whose corners and faces they are.
pub mod card;
pub mod crowding;
pub mod lens;
pub mod opengl;
pub mod sheets;
pub mod drawing;
pub mod letter;
pub mod placements;
pub mod screen;
pub mod view;
pub mod eye;
pub mod faces;
pub mod fade;
pub mod flat;
pub mod owner;
pub mod placing;
pub mod rooms;
pub mod shadows;
mod strays;
pub mod things;
