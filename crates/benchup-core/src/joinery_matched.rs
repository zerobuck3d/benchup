//! A library joint partitions the shared stock along the actual drawn section.
//! At a flush seam the rail gains its tongue inside the receiver instead.
use super::*;
use crate::router::{self, Settings};

impl JointSettings {
    pub fn supports_face_contact(&self) -> bool {
        self.matched.is_some() || self.kind.supports_face_contact()
    }

    pub fn title(&self) -> &str {
        self.matched
            .as_ref()
            .and_then(|p| p.bit.as_ref())
            .map_or_else(|| self.kind.label(), |bit| bit.title())
    }
}

impl JoineryOptions {
    pub(super) fn check_matched(
        &self,
        settings: &JointSettings,
        profile: &Settings,
    ) -> Result<(), &'static str> {
        let (d, u) = (settings.depth_axis, settings.width_axis);
        let (lo, hi) = self.geometry.bounds;
        let [a, b] = self.bounds;
        let size = hi - lo;
        if d >= 3
            || u >= 3
            || d == u
            || size[u] > size[3 - d - u] + EPS
            || joint_direction(a, b, lo, hi, d).is_none()
        {
            return Err(tr!("joinery.no_supported_orientation"));
        }
        let depth = if self.has_face_contact() {
            b.1[d] - b.0[d]
        } else {
            size[d]
        };
        if profile.depth > depth + EPS {
            return Err(tr!("bits.joint_depth"));
        }
        profile.bit_contour(size[u])?;
        Ok(())
    }
}

impl JointStock {
    pub(super) fn cut_matched(
        &self,
        settings: &JointSettings,
        profile: &Settings,
        solids: &mut [Vec<Polygon>; 2],
    ) -> Result<(), &'static str> {
        let (d, u) = (settings.depth_axis, settings.width_axis);
        let v = 3 - d - u;
        let (lo, hi) = self.geometry.bounds;
        let axes = self.geometry.frame;
        let frame = self.frame;
        let eps = frame.epsilon;
        let forward = self.options().forward(d);
        let mut start = lo;
        if !forward {
            start[d] = hi[d];
        }
        let local = |point| frame.local(axes.world(point));
        let along = |axis| local(start + DVec3::AXES[axis]) - local(start);
        let scale = along(u).length();
        let pad = eps * 32.;
        let width = along(u).normalize();
        let inward = along(d).normalize() * if forward { 1. } else { -1. };
        let tangent = along(v).normalize();
        let span = hi - lo;
        let ends = [
            local(start) - tangent * pad,
            local(start) + tangent * (span[v] * scale + pad),
        ];
        let flush = self.contact_axis.is_some();
        let shared = if flush {
            let mut end = start + DVec3::AXES[u] * span[u] + DVec3::AXES[v] * span[v];
            end[d] += if forward {
                profile.depth
            } else {
                -profile.depth
            };
            prism(
                box_points(start.min(end), start.max(end)).map(|p| axes.world(p)),
                frame,
            )?
        } else {
            self.overlap.clone()
        };

        // Both passes use the same datum. The cope describes waste measured
        // back from the tip, so convert it to retained material at the seam.
        let section = |cope| {
            let mut cutter = profile.clone();
            std::sync::Arc::make_mut(cutter.bit.as_mut().unwrap()).cope = cope;
            let mut path = cutter.bit_contour(span[u])?;
            if cope {
                for p in &mut path {
                    p.x = cutter.depth - p.x;
                }
            }
            let ring = router::library_ring(&path, span[u], scale, pad);
            let tool = router::sweep(ends, [width, inward], &ring, true, None, eps)?;
            csg::apply(shared.clone(), tool, Boolean::Intersect, eps)
        };
        let tongue = section(true)?;
        let pocket = section(false)?;
        let (tool, op) = if flush {
            (tongue, Boolean::Union)
        } else {
            (
                csg::apply(shared, tongue, Boolean::Difference, eps)?,
                Boolean::Difference,
            )
        };
        solids[0] = csg::apply(std::mem::take(&mut solids[0]), tool, op, eps)?;
        solids[1] = csg::apply(
            std::mem::take(&mut solids[1]),
            pocket,
            Boolean::Difference,
            eps,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{Node, Pattern};

    #[test]
    fn matched_joint_on_flush_and_overlapping_stock() {
        for flush in [false, true] {
            for pattern in [
                Pattern::Shaker,
                Pattern::Ogee,
                Pattern::Matched {
                    joint: true,
                    nodes: vec![Node::new(0., 0.), Node::new(0., 0.002)],
                },
            ] {
                for reverse in [false, true] {
                    let (mut model, mut ids) = super::super::tests::pair();
                    if flush {
                        model
                            .move_selection(&BTreeSet::from([ids[1]]), DVec3::X * 0.05)
                            .unwrap();
                    }
                    if reverse {
                        ids.swap(0, 1);
                    }
                    let mut profile = Settings::matched_bit(pattern.clone());
                    profile.reverse = reverse;
                    let clearance = if reverse { 0.0002 } else { 0. };
                    std::sync::Arc::make_mut(profile.bit.as_mut().unwrap()).clearance = clearance;
                    let expected =
                        0.1 * (0.04 * if flush { 0.6 } else { 0.55 } - clearance * profile.depth);
                    let settings = JointSettings {
                        kind: JointKind::TongueGroove,
                        width_axis: 2,
                        matched: Some(profile),
                        ..Default::default()
                    };
                    assert_eq!(model.supported_joinery_axes(ids, &settings), vec![(0, 2)]);
                    model
                        .test_cut_joint(ids, &settings)
                        .unwrap_or_else(|e| panic!("{flush} {pattern:?} {reverse} {e}"));
                    let volume: f64 = ids.iter().map(|&id| model.solid_volume(id).unwrap()).sum();
                    assert!((volume - expected).abs() < 1e-9, "{volume} != {expected}");
                    assert!(
                        model
                            .boolean_solids(ids[0], ids[1], crate::SolidOperation::Intersect)
                            .is_err()
                    );
                }
            }
        }
    }
}
