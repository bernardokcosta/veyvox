/**
 * The listed microphone a capture track records from, or null when the list
 * does not tell. A capture of the OS default reports the alias `default` in
 * Chromium, so the real device is the one in the same group; when a group has
 * several microphones, the alias label ends with the real device's label.
 */
export function findActiveInputDevice(
  track: Pick<MediaStreamTrack, 'label' | 'getSettings'>,
  inputs: readonly MediaDeviceInfo[],
): MediaDeviceInfo | null {
  const { deviceId, groupId } = track.getSettings();
  const devices = inputs.filter(d => d.deviceId !== 'default' && d.deviceId !== 'communications');
  const exact = devices.find(d => d.deviceId === deviceId);
  if (exact) return exact;
  const group = groupId ? devices.filter(d => d.groupId === groupId) : [];
  if (group.length === 1) return group[0]!;
  return group.find(d => d.label !== '' && track.label.endsWith(d.label)) ?? null;
}
