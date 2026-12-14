use gpui::{Pixels, px};

#[derive(Clone, Copy)]
pub(super) struct SegmentMetrics {
    pub minimum: Pixels,
    pub label: Pixels,
    pub collapsible: bool,
    pub padding: Pixels,
}

pub(super) struct SegmentLayout {
    pub width: Pixels,
    pub label: bool,
    pub padding: Pixels,
}

pub(super) fn allocate(
    metrics: &[SegmentMetrics],
    available: Pixels,
    gap: Pixels,
    minimum_label: Pixels,
) -> Vec<SegmentLayout> {
    // At larger saved font sizes the active label can leave too little room
    // for the inactive icons' usual padding. Keep the active label and every
    // icon intact, spending those inactive margins before overflowing.
    let natural_minimum: Pixels = metrics.iter().map(|segment| segment.minimum).sum();
    let padding_budget: Pixels = metrics
        .iter()
        .filter(|segment| segment.collapsible)
        .map(|segment| segment.padding * 2.0)
        .sum();
    let fraction = if padding_budget > px(0.0) {
        (f32::from((natural_minimum - available).max(px(0.0))) / f32::from(padding_budget)).min(1.0)
    } else {
        0.0
    };
    let paddings: Vec<Pixels> = metrics
        .iter()
        .map(|segment| {
            if segment.collapsible && fraction > 0.0 {
                // Round inward so subpixel sums never push the last icon
                // outside the width that the container query supplied.
                (segment.padding - (segment.padding * fraction).ceil()).max(px(0.0))
            } else {
                segment.padding
            }
        })
        .collect();
    let minimums: Vec<Pixels> = metrics
        .iter()
        .zip(&paddings)
        .map(|(segment, padding)| segment.minimum - (segment.padding - *padding) * 2.0)
        .collect();
    let minimum: Pixels = minimums.iter().copied().sum();
    let remaining = (available - minimum).max(px(0.0));
    let mut labelled: Vec<usize> = metrics
        .iter()
        .enumerate()
        .filter_map(|(index, segment)| segment.collapsible.then_some(index))
        .collect();
    while labelled
        .iter()
        .map(|index| gap + metrics[*index].label.min(minimum_label))
        .sum::<Pixels>()
        > remaining
    {
        labelled.pop();
    }
    let mut sorted: Vec<Pixels> = labelled.iter().map(|index| metrics[*index].label).collect();
    sorted.sort_by(|left, right| left.partial_cmp(right).unwrap());
    let mut budget = remaining - gap * labelled.len() as f32;
    let mut cap = px(0.0);
    for (index, width) in sorted.iter().enumerate() {
        cap = budget / (sorted.len() - index) as f32;
        if cap <= *width {
            break;
        }
        budget -= *width;
    }
    metrics
        .iter()
        .enumerate()
        .map(|(index, segment)| {
            let show_label = !segment.collapsible || labelled.contains(&index);
            SegmentLayout {
                width: minimums[index]
                    + if segment.collapsible && show_label {
                        gap + segment.label.min(cap)
                    } else {
                        px(0.0)
                    },
                label: show_label,
                padding: paddings[index],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> [SegmentMetrics; 3] {
        [
            SegmentMetrics {
                minimum: px(100.0),
                label: px(60.0),
                collapsible: false,
                padding: px(8.0),
            },
            SegmentMetrics {
                minimum: px(32.0),
                label: px(40.0),
                collapsible: true,
                padding: px(8.0),
            },
            SegmentMetrics {
                minimum: px(32.0),
                label: px(70.0),
                collapsible: true,
                padding: px(8.0),
            },
        ]
    }

    #[test]
    fn active_label_stays_full_while_inactive_labels_shorten_then_disappear() {
        let metrics = metrics();
        let full = allocate(&metrics, px(284.0), px(5.0), px(24.0));
        assert_eq!(
            full.iter().map(|s| s.width).collect::<Vec<_>>(),
            vec![px(100.0), px(77.0), px(107.0)]
        );
        let clipped = allocate(&metrics, px(234.0), px(5.0), px(24.0));
        assert_eq!(
            clipped.iter().map(|s| s.width).collect::<Vec<_>>(),
            vec![px(100.0), px(67.0), px(67.0)]
        );
        let one_label = allocate(&metrics, px(193.0), px(5.0), px(24.0));
        assert!(one_label[1].label);
        assert!(!one_label[2].label);
        assert_eq!(one_label[0].width, px(100.0));
        let icons = allocate(&metrics, px(164.0), px(5.0), px(24.0));
        assert_eq!(
            icons.iter().map(|s| s.label).collect::<Vec<_>>(),
            vec![true, false, false]
        );
        assert_eq!(icons.iter().map(|s| s.width).sum::<Pixels>(), px(164.0));
    }

    #[test]
    fn short_labels_keep_their_natural_width_and_empty_controls_are_valid() {
        let metrics = [
            SegmentMetrics {
                minimum: px(32.0),
                label: px(10.0),
                collapsible: true,
                padding: px(8.0),
            },
            SegmentMetrics {
                minimum: px(32.0),
                label: px(70.0),
                collapsible: true,
                padding: px(8.0),
            },
        ];
        let layout = allocate(&metrics, px(114.0), px(5.0), px(24.0));
        assert_eq!(layout[0].width, px(47.0));
        assert_eq!(layout[1].width, px(67.0));
        assert!(allocate(&[], px(0.0), px(5.0), px(24.0)).is_empty());
    }

    #[test]
    fn inactive_padding_yields_to_the_full_selected_label_before_icons_overflow() {
        let metrics = [
            SegmentMetrics {
                minimum: px(100.0),
                label: px(63.0),
                collapsible: false,
                padding: px(8.0),
            },
            SegmentMetrics {
                minimum: px(32.0),
                label: px(40.0),
                collapsible: true,
                padding: px(8.0),
            },
            SegmentMetrics {
                minimum: px(32.0),
                label: px(60.0),
                collapsible: true,
                padding: px(8.0),
            },
            SegmentMetrics {
                minimum: px(32.0),
                label: px(120.0),
                collapsible: true,
                padding: px(8.0),
            },
        ];
        for available in 148..=196 {
            let layout = allocate(&metrics, px(available as f32), px(5.0), px(32.0));
            assert_eq!(layout[0].width, px(100.0));
            assert_eq!(layout[0].padding, px(8.0));
            assert!(layout[0].label);
            assert!(
                layout.iter().map(|segment| segment.width).sum::<Pixels>() <= px(available as f32)
            );
            for segment in &layout[1..] {
                assert!(!segment.label);
                assert!(segment.width >= px(16.0), "the icon and borders must fit");
                assert!(segment.padding >= px(0.0));
            }
        }
    }
}
