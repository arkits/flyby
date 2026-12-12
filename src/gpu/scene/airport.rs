//! Static airside geometry for the bundled two-runway field, in metres.
use super::*;

type Paint = [f32; 4];
const CLADDING: Paint = [0.65, 0.67, 0.66, MAT_BUILDING];
const STEEL: Paint = [0.23, 0.27, 0.30, MAT_MATTE];
const GLASS: Paint = [0.09, 0.22, 0.29, MAT_METAL];
const WHITE: Paint = [0.89, 0.86, 0.79, MAT_MATTE];
const AMBER: Paint = [0.97, 0.56, 0.07, MAT_MATTE];
const LAMP: Paint = [1.0, 0.94, 0.77, MAT_UNLIT];

fn quad(out: &mut Vec<Vertex>, corners: [[f32; 3]; 4], normal: [f32; 3], color: Paint) {
    out.extend([0, 1, 2, 0, 2, 3].map(|i| Vertex {
        pos: corners[i],
        normal,
        color,
    }));
}

fn block(out: &mut Vec<Vertex>, center: [f32; 3], size: [f32; 3], color: Paint) {
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let mut normal = [0.0; 3];
            normal[axis] = side;
            let points = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[u, v]| {
                let mut offset = normal;
                offset[(axis + 1) % 3] = u * side;
                offset[(axis + 2) % 3] = v;
                std::array::from_fn(|i| center[i] + offset[i] * size[i] * 0.5)
            });
            quad(out, points, normal, color);
        }
    }
}

fn paving(m: &mut FieldMesh, x: f32, z: f32, w: f32, d: f32, color: Paint) {
    let (l, r, a, b) = (x - w * 0.5, x + w * 0.5, z - d * 0.5, z + d * 0.5);
    quad(
        &mut m.decals,
        [[l, 0., a], [l, 0., b], [r, 0., b], [r, 0., a]],
        [0., 1., 0.],
        color,
    );
}

pub(super) fn build(m: &mut FieldMesh, field: &Field) {
    let asphalt = [0.29, 0.30, 0.31, MAT_MARKING];
    paving(m, -131., 313., 320., 894., [0.47, 0.46, 0.44, MAT_BUILDING]);
    paving(m, 11., 0., 24., 2830., asphalt);
    for z in [-1403., -900., -440., 12., 510., 920., 1403.] {
        paving(m, 42., z, 84., 22., asphalt);
        paving(m, 42., z, 62., 0.45, AMBER);
    }
    paving(m, 11., 0., 0.48, 2810., AMBER);
    for i in 0..9 {
        let z = 30. + 80. * i as f32;
        paving(m, -61., z, 144., 0.44, AMBER);
        paving(m, -121., z, 0.5, 18., AMBER);
        for dz in [-31., 31.] {
            paving(m, -89., z + dz, 100., 0.42, WHITE);
        }
    }
    let out = &mut m.opaque;
    // Service hangars, inset sliding doors, clerestory bands and roof vents.
    for i in 0..4 {
        let z = 30. + 80. * i as f32;
        block(out, [-183., 9., z], [57., 18., 65.], CLADDING);
        block(out, [-183., 18.2, z], [61., 1., 68.], STEEL);
        block(out, [-154., 7., z], [1.2, 14., 54.], STEEL);
        for j in -4..=4 {
            let door = z + 5.8 * j as f32;
            block(out, [-153.2, 6.8, door], [0.6, 13.6, 5.56], CLADDING);
            block(out, [-152.8, 10.8, door], [0.3, 1.4, 5.1], GLASS);
        }
        for dz in [-18., 0., 18.] {
            block(out, [-185., 19.3, z + dz], [8., 1.6, 4.], CLADDING);
            block(out, [-152.3, 15., z + dz], [0.5, 0.55, 2.], LAMP);
        }
    }
    // Glazed terminal, projecting concourse and five boarding bridges.
    block(out, [-205., 8., 510.], [72., 16., 370.], CLADDING);
    block(out, [-164., 9., 510.], [12., 14., 373.], GLASS);
    for y in [3., 9., 16.] {
        block(out, [-165., y, 510.], [24., 0.9, 378.], WHITE);
    }
    for i in 0..47 {
        block(out, [-157.6, 9., 326. + 8. * i as f32], [0.9, 14., 0.6], STEEL);
    }
    for i in 0..5 {
        let z = 350. + 80. * i as f32;
        block(out, [-143., 5., z], [32., 3.6, 4.8], CLADDING);
        block(out, [-127., 3.4, z], [6., 6.8, 6.], STEEL);
        block(out, [-201., 17., z], [12., 2., 9.], STEEL);
    }
    // Tower with wraparound observation room, balcony and antenna mast.
    for (y, w, h, c) in [
        (3., 33., 6., CLADDING),
        (26., 10., 44., CLADDING),
        (47., 16., 4., STEEL),
        (49., 25., 1., WHITE),
        (52., 20., 5., GLASS),
        (55., 24., 1.2, STEEL),
        (60., 0.55, 10., WHITE),
        (65., 0.9, 0.9, [1., 0.05, 0.02, MAT_UNLIT]),
    ] {
        block(out, [-145., y, -59.], [w, h, w], c);
    }
    for i in -2..=2 {
        for side in [-10., 10.] {
            block(out, [-145. + 5. * i as f32, 52., -59. + side], [0.35, 5., 0.35], STEEL);
            block(out, [-145. + side, 52., -59. + 5. * i as f32], [0.35, 5., 0.35], STEEL);
        }
    }
    // Use the same pose as the runway paint, including the crossing runway.
    for runway in &field.pc2 {
        let axis = make_axis(&runway.pos);
        for i in -25i32..=25 {
            for side in [-31.5, 31.5] {
                let p = conv_l2g(&Point::new(side, 0.32, i as f64 * 60.), &axis);
                // Keep the crossing and the taxiway exits clear.
                if field.pc2.iter().any(|other| {
                    let local = conv_g2l(&p, &make_axis(&other.pos));
                    local.x.abs() < 30. && local.z.abs() < 1500.
                }) {
                    continue;
                }
                let lamp = if i.abs() == 25 {
                    [0.1, 1., 0.44, MAT_UNLIT]
                } else {
                    LAMP
                };
                block(out, p3(&p), [0.68, 0.56, 0.68], lamp);
            }
        }
    }
}
