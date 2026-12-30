//! What stands about the world that it did not grow, as a client is told
//! of it: a den, a hub or a bridge, wherever it is. A client past the tiles it is
//! sent draws the far ground from the world as generated, and these stand
//! on it.

use common::Cover;
use serde::{Deserialize, Serialize};

use crate::{bridge::Bridge, den::DenLook};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Place {
    /// A den, about the tile its pack stands on.
    Den(DenLook),
    /// A hub, about its hearth: each tile of its ground players changed,
    /// by its place from the hearth's, as it stands now, open to the sky.
    /// A tile of these holds nothing the world grew there but what its
    /// cover says. And the tiles of what its settlers are to take down, of its
    /// ground or no more.
    Hub { stands: Vec<(i16, i16, Cover)>, falls: Vec<(i16, i16)> },
    /// A bridge, about the tile its first end lies on: as far as it is built,
    /// or where one may be and is not begun.
    Bridge(Bridge),
}
