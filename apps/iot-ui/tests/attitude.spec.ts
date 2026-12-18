import { describe, expect, it } from 'vitest';
import {
  BOARD_AXES,
  IDENTITY,
  matrix3d,
  projectVector,
  quatAngle,
  quatFromAxisAngle,
  quatFromTilt,
  quatMultiply,
  quatNormalize,
  rotateVector,
  slerp,
  type Vec3,
} from '../src/attitude';

const DEG = Math.PI / 180;

function close(actual: Vec3, expected: Vec3): void {
  expected.forEach((value, index) => expect(actual[index]).toBeCloseTo(value, 5));
}

/** Mirrors the firmware's roll/pitch derivation from raw accelerometer counts. */
function tiltFromAccel([ax, ay, az]: Vec3): [number, number, number] {
  const roll = Math.atan2(ay, az) / DEG;
  const pitch = Math.atan2(ax, Math.hypot(ay, az)) / DEG;
  return [Math.round(roll * 10), Math.round(pitch * 10), 0];
}

describe('attitude quaternions', () => {
  it('keeps the board frame: X right, Y down, Z out with the USB end on +X', () => {
    expect(BOARD_AXES.map((axis) => axis.id)).toEqual(['x', 'y', 'z']);
    expect(projectVector(BOARD_AXES[0].vector)[0]).toBeCloseTo(1, 5);
    expect(projectVector(BOARD_AXES[1].vector)[1]).toBeCloseTo(1, 5);
    expect(projectVector(BOARD_AXES[2].vector)).toEqual([-0.62, 0.62]);
  });

  it('treats a flat board as identity and composes roll, pitch, yaw in board order', () => {
    expect(quatFromTilt(tiltFromAccel([0, 0, 1_000]))).toEqual(IDENTITY);

    const expected = quatMultiply(
      quatFromAxisAngle('z', -45),
      quatMultiply(quatFromAxisAngle('x', 20), quatFromAxisAngle('y', 30)),
    );
    expect(quatAngle(quatFromTilt([300, -200, 450]), expected)).toBeCloseTo(0, 4);
  });

  it('maps known physical poses to the matching board rotation', () => {
    // Raising the USB/right edge 30° tilts around board Y and brings +X out of the screen.
    const raisedUsb = quatFromTilt(tiltFromAccel([0, -500, 866]));
    close(rotateVector(raisedUsb, [1, 0, 0]), [Math.cos(30 * DEG), 0, Math.sin(30 * DEG)]);
    close(rotateVector(raisedUsb, [0, 1, 0]), [0, 1, 0]);

    // Raising the top edge 30° tilts around board X and brings -Y toward the viewer.
    const raisedTop = quatFromTilt(tiltFromAccel([500, 0, 866]));
    close(rotateVector(raisedTop, [0, -1, 0]), [0, -Math.cos(30 * DEG), Math.sin(30 * DEG)]);
    close(rotateVector(raisedTop, [0, 1, 0]), [0, Math.cos(30 * DEG), -Math.sin(30 * DEG)]);
    close(rotateVector(raisedTop, [1, 0, 0]), [1, 0, 0]);

    // Positive gyro Z yaw is counter-clockwise viewed from the front: USB turns up the screen.
    const yawed = quatFromTilt([0, 0, 900]);
    close(rotateVector(yawed, [1, 0, 0]), [0, -1, 0]);
    close(rotateVector(yawed, [0, 1, 0]), [1, 0, 0]);
  });

  it('keeps the measured rest pose nearly flat with the right tilt signs', () => {
    const measured = tiltFromAccel([26, 52, 1_016]);
    expect(measured).toEqual([29, 15, 0]);
    const q = quatFromTilt(measured);
    expect(quatAngle(q, IDENTITY)).toBeCloseTo(3.27, 1);
    expect(rotateVector(q, [1, 0, 0])[2]).toBeLessThan(0);
    expect(rotateVector(q, [0, -1, 0])[2]).toBeGreaterThan(0);
  });

  it('interpolates on the shortest arc and normalizes degenerate input', () => {
    const half = slerp(IDENTITY, quatFromAxisAngle('z', 180), 0.5);
    expect(quatAngle(IDENTITY, half)).toBeCloseTo(90, 5);
    expect(Math.hypot(...half)).toBeCloseTo(1, 6);
    expect(quatNormalize([0, 0, 0, 0])).toEqual(IDENTITY);
  });

  it('emits a column-major CSS matrix3d and rotates body vectors', () => {
    expect(matrix3d(IDENTITY)).toBe('matrix3d(1.00000,0,0,0,0,1.00000,0,0,0,0,1.00000,0,0,0,0,1.00000)');
    const rotated = rotateVector(quatFromAxisAngle('z', 90), [1, 0, 0]);
    expect(rotated[0]).toBeCloseTo(0, 5);
    expect(rotated[1]).toBeCloseTo(1, 5);
    expect(rotated[2]).toBeCloseTo(0, 5);
  });
});
