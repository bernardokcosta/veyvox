//! The role a bot gets in a space for what a manager allowed it. It belongs to the
//! bot: nobody else gets it, it is not deleted by itself, and it goes when the bot
//! leaves. Otherwise it is a role like any other.

use veyvox_domain::{
    ids::{RoleId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::{
    role_order::renumber,
    roles::{delete_role_rows, is_name_taken},
    view::DEFAULT_ROLE_COLOR,
};
use crate::{App, Result, accounts::ProfileRow, clock};

impl App {
    /// Makes the managed role of a bot that was just added to a space, at the bottom
    /// of the hierarchy, and tells everybody there. The caller has checked that the bot
    /// asked for these permissions and that whoever adds it has them.
    ///
    /// # Errors
    ///
    /// Refuses with `bot_not_found` an account that does not exist.
    pub fn create_managed_role(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        bot_id: UserId,
        permissions: Permissions,
    ) -> Result<RoleId> {
        let role_id = self.ids.next(RoleId::new);
        let name = free_name(write, space_id, &name_of(write, bot_id)?, None)?;
        write.execute(
            "INSERT INTO roles (id, space_id, name, color, position, permissions, managed_bot_id, created_at) \
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7)",
            params![role_id, space_id, name, DEFAULT_ROLE_COLOR, permissions, bot_id, clock::now()],
        )?;
        write.execute(
            "INSERT INTO member_roles (space_id, user_id, role_id) VALUES (?1, ?2, ?3)",
            (space_id, bot_id, role_id),
        )?;
        renumber(write, space_id)?;

        self.facts.refresh_space(write, space_id)?;
        self.announce_access(write, space_id);
        Ok(role_id)
    }

    /// Deletes the managed role of a bot in a space, if it has one, and returns whether
    /// it had. The caller refreshes the facts and tells people;
    /// [`App::remove_member`] does all of it.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn delete_managed_role(
        &self,
        write: &Write<'_>,
        space_id: SpaceId,
        bot_id: UserId,
    ) -> Result<bool> {
        let role_id: Option<RoleId> = write
            .prepare_cached("SELECT id FROM roles WHERE space_id = ?1 AND managed_bot_id = ?2")?
            .query_row((space_id, bot_id), |row| row.get(0))
            .optional()?;
        let Some(role_id) = role_id else {
            return Ok(false);
        };

        delete_role_rows(write, space_id, role_id)?;
        Ok(true)
    }

    /// Gives the managed roles of a bot its name after that changed, in place of
    /// whatever they were called, and tells everybody in those spaces.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn rename_managed_roles(&self, write: &mut Write<'_>, bot_id: UserId) -> Result<()> {
        let name = name_of(write, bot_id)?;
        let roles: Vec<(RoleId, SpaceId, String)> = write
            .prepare_cached("SELECT id, space_id, name FROM roles WHERE managed_bot_id = ?1")?
            .query_map([bot_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<_, _>>()?;

        for (role_id, space_id, old) in roles {
            let new = free_name(write, space_id, &name, Some(role_id))?;
            if new != old {
                write.execute("UPDATE roles SET name = ?2 WHERE id = ?1", (role_id, new))?;
                self.announce_access(write, space_id);
            }
        }
        Ok(())
    }
}

fn name_of(connection: &Connection, bot_id: UserId) -> Result<String> {
    let bot = ProfileRow::load(connection, bot_id)?.ok_or(ErrorCode::BotNotFound)?;
    Ok(bot.shown_name().trim().to_owned())
}

/// `name`, or the first of "name (2)", "name (3)" that no other role has.
fn free_name(
    connection: &Connection,
    space_id: SpaceId,
    name: &str,
    except: Option<RoleId>,
) -> Result<String> {
    let mut free = name.to_owned();
    let mut number = 1;
    while is_name_taken(connection, space_id, &free, except)? {
        number += 1;
        free = format!("{name} ({number})");
    }
    Ok(free)
}
