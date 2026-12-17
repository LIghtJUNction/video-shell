// Software rasterizer for two original enamel sculptures. Interpolated normals,
// moving softboxes and a shallow telephoto camera. BGRA, transparent surround.
#include <algorithm>
#include <cmath>
#include <vector>
using namespace std;
struct V {
  float x, y, z;
  V operator+(V b) const { return {x + b.x, y + b.y, z + b.z}; }
  V operator-(V b) const { return {x - b.x, y - b.y, z - b.z}; }
  V operator*(float k) const { return {k * x, k * y, k * z}; }
  float dot(V b) const { return x * b.x + y * b.y + z * b.z; }
  V cross(V b) const {
    return {y * b.z - z * b.y, z * b.x - x * b.z, x * b.y - y * b.x};
  }
  V norm() const { return *this * (1.f / sqrtf(dot(*this) + 1e-15f)); }
};
struct Node {
  V p, n;
};
float sq(float x) { return x * x; }
float band(float x, float w, float s) {
  return min(1.f, max(0.f, (w - fabsf(x)) / s + .5f));
}
struct Pixel {
  unsigned char b, g, r, a;
};
unsigned char sat(float x) { return max(0.f, min(255.f, x)); }
Pixel shade(V p, V n, float t, int mat) {
  if (n.z < 0)
    n = n * -1;
  float f = 1 - n.z;
  V eye = V{-p.x * .12f, -p.y * .12f, 1}.norm();
  V r = n * (2 * n.dot(eye)) - eye;
  float m = r.y + .24f * r.x + .12f * r.z + .12f * sinf(t * .8f);
  float l = r.x - .19f * r.y - .15f * r.z + .14f * cosf(t);
  float fill = .55f + .32f * n.y - .27f * n.x + .12f * n.z;
  float silk = .55f + .45f * cosf(8 * m + .7f);
  float hot =
      band(m - .62f, .18f, .23f) * (.35f + .65f * band(l + .24f, .83f, .08f)) +
      .76f * band(m + .64f, .11f, .12f) * band(l - .28f, .68f, .14f);
  float window = band(m - .63f, .082f, .035f) * band(l + .28f, .43f, .06f) *
                 band(r.z - .45f, .6f, .06f);
  float key = 1.14f * window +
              band(l + .815f, .074f, .06f) * band(m - .11f, .62f, .10f) +
              .78f * band(l - .91f, .044f, .05f) * band(m, .59f, .06f) +
              .92f * band(m + .67f, .018f, .027f) * band(l, .66f, .035f);
  float edge = f * f * f, br = .26f + .47f * fill + .2f * silk + .45f * hot;
  float rim = band(r.z + .79f, .15f, .27f);
  float light = (key * (.52f + f * .7f) + .31f * hot + .3f * rim + edge * .89f);
  float spec = 215 * light;
  float v = .2f + .8f * powf(std::max(0.f, br), 1.5f);
  if (mat == 2) {
    float e = (.51f + .49f * cosf(8 * m + 1.3f)) * (.45f + .55f * fill);
    float s = 19 + 173 * e + spec * 1.38f + 56 * rim;
    return {sat(1.025f * s + 6), sat(s), sat(s * .99f), 255};
  }
  if (mat == 1) {
    float trans = band(m + .25f, .25f, .45f);
    return {sat(14 + 12 * v + spec * .95f + 9 * trans),
            sat(5 + 14 * v + spec * .86f),
            sat(58 + 200 * v + spec + 39 * trans + 60 * rim), 255};
  }
  return {sat(1 + 6 * v + spec * .9f),
          sat(5 + 68 * v * v + spec * 1.08f + 32 * rim),
          sat(64 + 204 * v + spec * 1.1f + 42 * rim), 255};
}
extern "C" void render(Pixel *img, int N, int mat, float ax, float ay, float az,
                       float t) {
  const int A = 400, B = 100;
  vector<Node> q((B + 1) * A);
  vector<float> z(N * N, -10);
  float cx = cosf(ax), sx = sinf(ax), cy = cosf(ay), sy = sinf(ay),
        cz = cosf(az), sz = sinf(az);
  for (int i = 0; i < A; i++) {
    float u = 2 * M_PI * i / A;
    float x, y;
    if (mat == 1) {
      x = powf(sinf(u), 3.f);
      y = (13 * cosf(u) - 5 * cosf(2 * u) - 2 * cosf(3 * u) - cosf(4 * u) +
           2.7f) /
          16.0f;
    } else {
      float r = .39f + .61f * powf(.5f + .5f * cosf(5 * u), 2.65f);
      x = r * sinf(u);
      y = r * cosf(u);
    }
    for (int j = 0; j <= B; j++) {
      float v = M_PI * (j / (float)B - .5f);
      float a = cosf(v), b = sinf(v);
      float d = mat == 1 ? a : powf(max(a, 0.f), .64f);
      float xx = x * d, yy = y * d, zz = b * (mat == 1 ? .53f : .247f);
      if (mat == 1) {
        float a2 = a * a;
        xx = x * a2 + sinf(u) * (a - a2) * 1.1f;
        yy = y * a2 + cosf(u) * (a - a2) * .94f;
        zz *= .91f + .24f * xx * xx + .12f * yy;
      } else {
        zz *= .90f + .23f * (x * x + y * y) * d;
        zz += .047f * sinf(5 * u) * d * d;
      }
      float X = xx * cy + zz * sy, Z = zz * cy - xx * sy, Y = yy * cx - Z * sx;
      Z = yy * sx + Z * cx;
      q[j * A + i].p = {X * cz - Y * sz, X * sz + Y * cz, Z};
    }
  }
  for (int j = 0; j <= B; j++)
    for (int i = 0; i < A; i++) {
      V dx = q[j * A + (i + 1) % A].p - q[j * A + (i + A - 1) % A].p;
      V dy = q[min(j + 1, B) * A + i].p - q[max(0, j - 1) * A + i].p;
      q[j * A + i].n = dx.cross(dy).norm();
    }
  for (int j : {0, B})
    for (int i = 0; i < A; i++)
      q[j * A + i].n = q[(j ? B - 1 : 1) * A + i].n;
  float scale = .457f * N;
  auto tri = [&](const Node &a, const Node &b, const Node &c) {
    auto proj = [&](V p) {
      float k = scale / (1 - .12f * p.z);
      return V{p.x * k + N * .5f, N * .5f - p.y * k, p.z};
    };
    V v = proj(a.p), v1 = proj(b.p), v2 = proj(c.p), u = v1 - v, w = v2 - v;
    float det = u.x * w.y - w.x * u.y;
    if (fabsf(det) < 1e-7)
      return;
    int x1 = max(0, (int)ceilf(min({v.x, v1.x, v2.x}))),
        x2 = min(N - 1, (int)max({v.x, v1.x, v2.x}));
    int y1 = max(0, (int)ceilf(min({v.y, v1.y, v2.y}))),
        y2 = min(N - 1, (int)max({v.y, v1.y, v2.y}));
    float di = 1.f / det;
    for (int y = y1; y <= y2; y++)
      for (int x = x1; x <= x2; x++) {
        float k = ((x - v.x) * w.y - (y - v.y) * w.x) * di,
              g = ((y - v.y) * u.x - (x - v.x) * u.y) * di;
        if (k < -.0002f || g < -.0002f || k + g > 1.0002f)
          continue;
        int o = y * N + x;
        float dep = v.z + k * u.z + g * w.z;
        if (dep <= z[o])
          continue;
        z[o] = dep;
        float h = 1 - k - g;
        img[o] = shade(a.p * h + b.p * k + c.p * g,
                       (a.n * h + b.n * k + c.n * g).norm(), t, mat);
      }
  };
  for (int j = 0; j < B; j++)
    for (int i = 0; i < A; i++) {
      int a = j * A + i, b = j * A + (i + 1) % A;
      tri(q[a], q[b], q[b + A]);
      tri(q[a], q[b + A], q[a + A]);
    }
}
