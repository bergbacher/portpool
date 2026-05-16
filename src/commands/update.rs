use crate::update;
use anyhow::Result;

pub(crate) fn cmd_update(check: bool) -> Result<()> {
    update::check_and_apply(check)
}
