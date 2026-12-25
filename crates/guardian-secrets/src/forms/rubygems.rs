//! RubyGems.

use super::*;

pub(super) const ISSUER: Issuer =
    Issuer::stops("RubyGems", &[Form::token("RubyGems key", &["rubygems_"], is_hex, |t| sure(long(t.rest, 40)))]);
