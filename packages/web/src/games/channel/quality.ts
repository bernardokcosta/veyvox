/** Pings per second is 1000 divided by this. */
export const PING_MS = 250;
/** A ping without an answer for this long is lost. */
const LOST_AFTER_MS = 1_000;
/** Pings that are looked at together: the last ten seconds. */
const WINDOW = 40;
/** How much a new round trip changes the shown one. */
const NEWEST_SHARE = 0.2;

export interface Quality {
  rttMs?: number;
  lossPercent?: number;
}

/** How good the connection is, from small messages the server answers. */
export class QualityMeter {
  private pings: { sentAt: number; isAnswered: boolean }[] = [];
  private roundTrip: number | null = null;

  sent(now: number): void {
    this.pings.push({ sentAt: now, isAnswered: false });
    if (this.pings.length > WINDOW) {
      this.pings.shift();
    }
  }

  answered(sentAt: number, now: number): void {
    const ping = this.pings.find((one) => one.sentAt === sentAt);
    if (!ping || ping.isAnswered) {
      return;
    }
    ping.isAnswered = true;
    const measured = now - sentAt;
    this.roundTrip = this.roundTrip === null ? measured : this.roundTrip + (measured - this.roundTrip) * NEWEST_SHARE;
  }

  read(now: number): Quality {
    if (this.roundTrip === null) {
      return {};
    }
    const settled = this.pings.filter((ping) => ping.isAnswered || now - ping.sentAt > LOST_AFTER_MS);
    const lost = settled.filter((ping) => !ping.isAnswered).length;
    return {
      rttMs: Math.round(this.roundTrip),
      lossPercent: Math.round((100 * lost) / settled.length),
    };
  }

  forget(): void {
    this.pings = [];
    this.roundTrip = null;
  }
}
