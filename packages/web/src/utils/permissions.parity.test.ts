import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  canActOnMember, canEditRolesOf, canManageRoleAt, followsCategory, isHiddenFromEveryone, overrideChangeRefusal,
  overrideSetVersion, overrideVersion, PermissionBits, roleBitsChangeRefusal, rolePermissionsVersion,
} from '@veyvox/shared/src/permissions';

// The server decides, and the client shows beforehand what it will say. Both have to give
// the answers in this file; the Rust side is crates/domain/tests/permissions_parity.rs.
const cases = JSON.parse(readFileSync(
  join(import.meta.dirname, '../../../../crates/domain/tests/fixtures/permissions.json'), 'utf8',
));

const standing = ({ authority, topPosition }: { authority: string; topPosition: number }) => (
  { isOwner: authority === 'owner', isInstanceAdmin: authority === 'admin', topPosition }
);
const rule = (row: { allow: string; deny: string } | null) => (
  row && { allow: BigInt(row.allow), deny: BigInt(row.deny) }
);

describe('the permission rules of client and server', () => {
  it('have the same permissions', () => {
    const own = Object.entries(PermissionBits).map(([name, bit]) => ({ name, bit: String(bit) }));
    expect(own).toEqual(cases.permissions);
  });

  it('agree on who stands above whom', () => {
    for (const { actor, target, position, ...answers } of cases.hierarchy) {
      const [self, other] = [standing(actor), standing(target)];
      expect({
        act: canActOnMember(self, other),
        editOwnRoles: canEditRolesOf(self, self, true),
        editRoles: canEditRolesOf(self, other, false),
        manageRole: canManageRoleAt(self, position),
      }).toEqual(answers);
    }
  });

  it('agree on which changes somebody may not make', () => {
    for (const { held, before, after, refusal } of cases.roleChange) {
      expect(roleBitsChangeRefusal(BigInt(held), BigInt(before), BigInt(after))).toEqual(refusal);
    }
    for (const { held, before, after, refusal } of cases.overrideChange) {
      expect(overrideChangeRefusal(BigInt(held), rule(before), rule(after))).toEqual(refusal);
    }
  });

  it('call the same state by the same version', () => {
    for (const { permissions, version } of cases.roleVersion) {
      expect(rolePermissionsVersion(permissions)).toBe(version);
    }
    for (const { row, version } of cases.overrideVersion) {
      expect(overrideVersion(row)).toBe(version);
    }
  });

  it('agree on what a set of overrides means', () => {
    for (const { channel, category, hidden, follows, version } of cases.overrideSet) {
      expect(isHiddenFromEveryone(channel, cases.spaceId)).toBe(hidden);
      expect(followsCategory(channel, category)).toBe(follows);
      expect(overrideSetVersion(channel)).toBe(version);
    }
  });
});
