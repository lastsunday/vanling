/** Quaternion helpers for the CSS 3D attitude indicator (zero dependencies). */

export type Quat = readonly [w: number, x: number, y: number, z: number];
export type Vec3 = readonly [x: number, y: number, z: number];

/** Board frame: X right along the long edge (USB end), Y down the short edge, Z out of the front face; origin unspecified. */
export const BOARD_AXES: readonly { id: 'x' | 'y' | 'z'; label: string; vector: Vec3 }[] = [
  { id: 'x', label: 'X', vector: [1, 0, 0] },
  { id: 'y', label: 'Y', vector: [0, 1, 0] },
  { id: 'z', label: 'Z', vector: [0, 0, 1] },
];

export const IDENTITY: Quat = [1, 0, 0, 0];

export function quatMultiply(a: Quat, b: Quat): Quat {
  const [aw, ax, ay, az] = a;
  const [bw, bx, by, bz] = b;
  return [
    aw * bw - ax * bx - ay * by - az * bz,
    aw * bx + ax * bw + ay * bz - az * by,
    aw * by - ax * bz + ay * bw + az * bx,
    aw * bz + ax * by - ay * bx + az * bw,
  ];
}

export function quatNormalize(q: Quat): Quat {
  const length = Math.hypot(q[0], q[1], q[2], q[3]);
  if (length < 1e-9) {
    return IDENTITY;
  }
  return [q[0] / length, q[1] / length, q[2] / length, q[3] / length];
}

export function quatFromAxisAngle(axis: 'x' | 'y' | 'z', degrees: number): Quat {
  const half = (degrees * Math.PI) / 360;
  const s = Math.sin(half);
  const c = Math.cos(half);
  if (axis === 'x') {
    return [c, s, 0, 0];
  }
  if (axis === 'y') {
    return [c, 0, s, 0];
  }
  return [c, 0, 0, s];
}

/** Converts firmware roll/pitch/yaw (tenths of a degree) from QMI8658A axes into board-frame CSS rotation. */
export function quatFromTilt(tilt: readonly [number, number, number]): Quat {
  // QMI8658A is rotated 90° CCW on the PCB: sensor X = -board Y, sensor Y = -board X, sensor Z = board Z.
  const roll = quatFromAxisAngle('y', tilt[0] / 10);
  const pitch = quatFromAxisAngle('x', -tilt[1] / 10);
  const yaw = quatFromAxisAngle('z', -tilt[2] / 10);
  return quatNormalize(quatMultiply(yaw, quatMultiply(pitch, roll)));
}

export function slerp(a: Quat, b: Quat, t: number): Quat {
  let [bw, bx, by, bz] = b;
  let dot = a[0] * bw + a[1] * bx + a[2] * by + a[3] * bz;
  if (dot < 0) {
    dot = -dot;
    bw = -bw;
    bx = -bx;
    by = -by;
    bz = -bz;
  }
  if (dot > 0.9995) {
    return quatNormalize([
      a[0] + (bw - a[0]) * t,
      a[1] + (bx - a[1]) * t,
      a[2] + (by - a[2]) * t,
      a[3] + (bz - a[3]) * t,
    ]);
  }
  const theta = Math.acos(Math.min(1, Math.max(-1, dot)));
  const inverse = Math.sin(theta);
  const wa = Math.sin((1 - t) * theta) / inverse;
  const wb = Math.sin(t * theta) / inverse;
  return [
    a[0] * wa + bw * wb,
    a[1] * wa + bx * wb,
    a[2] * wa + by * wb,
    a[3] * wa + bz * wb,
  ];
}

/** Column-major `matrix3d(...)` for CSS `transform`. */
export function matrix3d(q: Quat): string {
  const [w, x, y, z] = quatNormalize(q);
  const xx = x * x;
  const yy = y * y;
  const zz = z * z;
  const xy = x * y;
  const xz = x * z;
  const yz = y * z;
  const wx = w * x;
  const wy = w * y;
  const wz = w * z;
  const m00 = 1 - 2 * (yy + zz);
  const m01 = 2 * (xy - wz);
  const m02 = 2 * (xz + wy);
  const m10 = 2 * (xy + wz);
  const m11 = 1 - 2 * (xx + zz);
  const m12 = 2 * (yz - wx);
  const m20 = 2 * (xz - wy);
  const m21 = 2 * (yz + wx);
  const m22 = 1 - 2 * (xx + yy);
  const fmt = (value: number) => (Math.abs(value) < 1e-6 ? '0' : value.toFixed(5));
  return `matrix3d(${[
    m00,
    m10,
    m20,
    0,
    m01,
    m11,
    m21,
    0,
    m02,
    m12,
    m22,
    0,
    0,
    0,
    0,
    1,
  ]
    .map(fmt)
    .join(',')})`;
}

/** Angle away from identity in degrees; handy for tests and smoothing checks. */
export function quatAngle(a: Quat, b: Quat): number {
  const dot = Math.abs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]);
  return (2 * Math.acos(Math.min(1, dot)) * 180) / Math.PI;
}

const DEPTH_SKEW = 0.62;

/** SVG projection of a board-space vector (Y down, Z out): Z falls diagonally down-left. */
export function projectVector(v: Vec3): [number, number] {
  return [v[0] - v[2] * DEPTH_SKEW, v[1] + v[2] * DEPTH_SKEW];
}

/** Rotates a 3-vector by the quaternion; used to project the body axes into the attitude SVG. */
export function rotateVector(q: Quat, v: Vec3): [number, number, number] {
  const [w, x, y, z] = quatNormalize(q);
  const [vx, vy, vz] = v;
  // t = 2 * cross(q.xyz, v); v' = v + w*t + cross(q.xyz, t)
  const tx = 2 * (y * vz - z * vy);
  const ty = 2 * (z * vx - x * vz);
  const tz = 2 * (x * vy - y * vx);
  return [
    vx + w * tx + (y * tz - z * ty),
    vy + w * ty + (z * tx - x * tz),
    vz + w * tz + (x * ty - y * tx),
  ];
}
