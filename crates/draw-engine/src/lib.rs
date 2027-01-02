//! Runtime-agnostic drawing engine core. WASM bindings live in `wasm`.

pub mod camera;
pub mod edit;
pub mod engine;
pub mod export;
pub mod freehand;
pub mod history;
pub mod interaction;
pub mod math;
pub mod pan;
pub mod render;
pub mod scene;
pub mod selection;
pub mod text;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use camera::{
    depth_unit, grid_decade, precise_zoom, zoom_to_fit_bounds_at, ORACLE_MAX_ZOOM, ORACLE_MIN_ZOOM,
};
pub use camera::{
    fit_bounds, interpolate_camera, normalize_zoom, pan_by, screen_to_world, visible_world_rect,
    wheel_zoom_scale, world_to_screen, zoom_at, zoom_to, zoom_to_fit_bounds, Camera, Offsets,
    Point, ViewportFit, WorldBounds, IDENTITY, MAX_ZOOM, MIN_ZOOM, ZOOM_STEP,
};
pub use edit::{
    align_elements, distribute_elements, expand_for_copy, expand_for_copy_among, expand_to_groups,
    expand_to_groups_among, flip_elements, group_patches, is_single_group, materialize,
    materialize_elements, reorder_elements, serialize_selection, ungroup_patches, AlignMode,
    FlipAxis, ZOrderMode,
};
pub use engine::CaptionAfter;
pub use engine::SelectionItem;
pub use engine::{
    sampled_colour, NoPiece, PieceBegun, PieceFacts, Sampled, TracingFacts, TracingPicture,
    UnderlayPlaced, PIECE_PAUSE_MS, SAMPLE_SIDE, UNDERLAY_STRENGTH, UNDERLAY_STRENGTH_MIN,
};
pub use engine::{
    ActPatch, AnimationDraft, EnterFacts, EntrancePatch, FilmFacts, JointFacts, JointMark,
    JointPlaced, MotionDraft, OnionGhost, PosedSelection, RigFacts, SceneFacts, ScenePlan, Shared,
    ACT_GAP_MS, CEL_GAP, CEL_HOLD_MS, JOINT_SNAP_PX, ONION_OPACITY, PIN_NEAR_SNAPS,
    PREVIEW_BLANK_MS, PREVIEW_MOVE_MS,
};
pub use engine::{
    ConvertTo, DrawEngine, EmbedFrame, EngineEvents, EraserMode, FrameRenameRequest, HoverCursor,
    LinearType, LinkDirection, NoopPainter, Notice, PaintView, Painter, Peer, PeerMark,
    PointerKind, SceneBox, SceneSheet, TextEditLayout, TextEditRequest, TextEditSession,
    TurnedScene, WidthUnit, ERASER_SIZE_DEFAULT, ERASER_SIZE_MAX, ERASER_SIZE_MIN,
};
pub use engine::{EditOutcome, FilmPart};
pub use export::{
    dark_mode_filter, elements_from_json, fit_thumbnail, font_face_files, insert_text_chunk,
    restore, scene_payload, scene_to_json, scene_to_svg, thumbnail_options, thumbnail_scale,
    thumbnail_step, ClipboardCopy, ClipboardFormat, ClipboardHost, ClipboardRefusal, ExportFrame,
    ExportOptions, ExportPalette, ExportScopeKind, OsidrawFile, PngError, Restore, RestoreRefusal,
    ShippedFace, ThumbnailJob, ThumbnailOf, ThumbnailStep, DEFAULT_EXPORT_PADDING, SCENE_FORMAT,
    SCENE_PAYLOAD_VERSION, SHIPPED_FONT_FACES, THUMBNAIL_MAX_SIDE,
};
pub use freehand::{points_bounds, Variability};
pub use history::SnapshotHistory;
pub use interaction::{
    constrain_to_angle, ease_out, is_degenerate_linear, is_degenerate_rect, is_linear_tool,
    is_shape_tool, is_toggle_tool, linear_from_drag, rect_from_drag, size_mapping, snap_move,
    snap_points, tool_for_chord, tool_for_key, Axis, DrawTool, LaserOptions, LaserPoint,
    LaserStroke, LaserTrails, LinearDrag, SnapGuide, SnapResult, ALL_TOOLS,
    CORNER_DETECTION_MAX_ANGLE_DEG, DEFAULT_LASER_COLOR, LASER_DECAY_LENGTH, LASER_DECAY_TIME_MS,
    LASER_MAX_TAIL_LENGTH, LASER_SIZE, LASER_STREAMLINE,
};
pub use math::{
    are_roughly_equal, bezier_point, bezier_point_at_fraction, catmull_rom_cubics, clamp,
    hash_string, lerp, round_half_up, round_px, shift_locked_angle, shift_locked_delta, smoothstep,
    Cubic, CURVE_TIGHTNESS, SHIFT_LOCKING_ANGLE,
};
pub use pan::{
    SecondaryPan, SecondaryPanEnd, SecondaryPanStart, SecondaryStep, SECONDARY_BUTTON_PAN_THRESHOLD,
};
pub use render::{
    canvas_text_align, dark_theme, default_arrowhead, font_string, is_roughable, light_theme,
    text_anchor_x, DrawTheme, GridSettings, DEFAULT_GRID_SIZE, DEFAULT_GRID_STEP, FONT_FAMILY,
    TEXT_LINE_HEIGHT,
};
pub use scene::motion::{
    bending, group_motion, moved, moved_since, period_ms, rigid_matrix, scene_motion,
    scene_motion_arriving, scene_motion_since, scene_movers, stiff, taken_up, Body, GroupMotion,
    Motion, MotionAmount, MotionKind, Moved, MAX_MOTIONS, MOTION_AMOUNTS, MOTION_KINDS,
};
pub use scene::rig::{
    acting_frame, acting_pivot, acts_as_one, acts_done_ms, acts_period, acts_turned_over, aim_turn,
    bounce_step, going_at, going_nowhere, gone_at, nearest_turn, pose_at, pose_matrix, reach_turns,
    scene_pose, shown_as, smooth_step, Act, ActEase, ActFrame, Cut, Joint, Places, Pose,
    ACTED_HOLD_MS, GOING_SETTLE_MS, MAX_ACTS, MAX_CUT_SAMPLES,
};
pub use scene::{
    apply_style_patch, attach_point, bindable_at, bump_version, create_element,
    create_element_default, default_element_style, element_bounds, element_center,
    element_rotated_bounds, hit_test, hit_test_element, is_auto_resize, is_bindable_element,
    is_binding_element, is_linear_element, is_path_a_loop_within, is_transparent, layout_label,
    linear_endpoints, linear_from_endpoints, linear_retarget, local_box, local_center, merge_style,
    new_element_id, normalize_rect, refresh_bindings, resolved_font_family,
    resolved_font_family_id, resolved_line_height, resolved_text_align, resolved_vertical_align,
    rotation_center, scene_bounds, scene_outline_bounds, segment_hits_element, source_text,
    Arrowhead, BigText, DrawElement, DrawElementStyle, DrawElementStylePatch, DrawElementType,
    FillStyle, Geometry, Rect, Scene, StrokeStyle, TextAlign, VerticalAlign, ARROWHEADS,
    BINDING_GAP, LABEL_PADDING, TEXT_ALIGNS, VERTICAL_ALIGNS,
};
pub use scene::{
    arrow_endpoints, classify, convex_hull, elongation, extract_features, kurtosis, polygon_area,
    principal_axes, principal_coords, recognize_shape, resample, skewness, standardized_moment,
    PrincipalAxes, RecognizedShape, StrokeFeatures, ARROW_MIN_SKEW, CLOSED_GAP_MAX_RATIO,
    CLOSED_SHAPE_MAX_DISTANCE, LINEAR_MAX_ELONGATION, LINEAR_MAX_SHAFT_DEVIATION,
    RECOGNITION_MIN_SCREEN_SIZE, RESAMPLE_N,
};
pub use scene::{
    centered_vertices, has_ratio, has_sides, outline as figure_outline, resolved_ratio,
    resolved_sides, FigureKind, FigureOutline, FigureParams, RATIO_RANGE, SIDES_RANGE,
};
pub use scene::{
    compute_bucket_fill, is_bucket_fill_compatible, is_restylable_fill, polygon_includes_point,
    polygon_includes_point_non_zero, polygon_signed_area, renders_opaque_fill,
    segment_intersection_point, BucketFill, BucketFillFailure, BucketFillInsertion,
    BucketFillOptions, Placement, BUCKET_FILL_COVER_MARGIN, BUCKET_FILL_GAP_TOLERANCE,
    BUCKET_FILL_REGION_MATCH_TOLERANCE, BUCKET_FILL_WIDE_GAP, BUCKET_FILL_WIDE_GAP_LIMIT,
    BUCKET_FILL_WIDE_GAP_ON_SCREEN, LINE_CONFIRM_THRESHOLD,
};
pub use scene::{
    cues_end, resolved_hold_ms, resolved_transition, reveal_at, scene_cues, scene_order, Cue,
    EnterKind, EnterSpeed, Entrance, Reveal, SceneTiming, SceneTransition, CUE_GAP_MS,
    DEFAULT_HOLD_MS, DRAW_MS_PER_UNIT, FADE_MS, FAST_FACTOR, GROUP_DRAW_MS, MAX_DRAW_MS,
    MAX_HOLD_MS, MIN_DRAW_MS, POP_MS, SHAPE_DRAW_MS, SLOW_FACTOR, TEXT_MS_PER_CHAR,
};
pub use scene::{
    default_frame_name, element_contains_frame, element_in_frame_bounds, element_intersects_frame,
    element_outline, element_overlaps_frame, fit_image, frame_children, frame_clip_bounds,
    frame_display_name, frame_for_element, frame_name_anchor, frame_style, is_frame, is_image,
    kept_by, locks_aspect_ratio, needs_frame_clip, outline_edges, outline_is_closed,
    segments_intersect, taken_in_by, ImageFit, FRAME_MIN_SIZE, FRAME_NAME_COLOR_DARK,
    FRAME_NAME_COLOR_LIGHT, FRAME_NAME_FONT_SIZE, FRAME_NAME_LINE_HEIGHT, FRAME_NAME_OFFSET_Y,
    FRAME_RADIUS, FRAME_STROKE, FRAME_STROKE_WIDTH, IMAGE_MIN_VIEWPORT_HEIGHT,
    IMAGE_VIEWPORT_FRACTION, IMAGE_VIEWPORT_MARGIN,
};
pub use scene::{
    embed_link, embed_src_of, is_allowed_embed_host, parse_timestamp, EmbedKind, EmbedLink,
    ALLOWED_EMBED_HOSTS, DEFAULT_EMBED_HEIGHT, DEFAULT_EMBED_WIDTH, HOST_PANEL_HEIGHT,
    HOST_PANEL_SCHEME, HOST_PANEL_WIDTH, VIDEO_EMBED_HEIGHT, VIDEO_EMBED_WIDTH,
};
pub use scene::{
    film_bars, film_fit, film_paper, film_size, film_window, window_between, FilmShape, FilmSize,
    FILM_RATES, MAX_FILM_SIDE,
};
pub use scene::{film_draws_with, DrawsWith, HandPose, Holding, Stint, Track};
pub use scene::{
    is_sound, voice_of, voice_plan, SceneVoice, VoiceFacts, VoicePlan, ENV_STEP_MS, MAX_GAIN,
    MAX_SOUND_CHARS, MAX_VOICE_ENV_CHARS, MAX_VOICE_ID_CHARS, MAX_VOICE_MS, MIN_GAIN, UNITY_GAIN,
};
pub use scene::{
    length_says, scene_hold_ms, scene_places, scenes_a_row, target_ms, within_units, LengthFrom,
    LengthSays, SceneShape, ScriptLine, CAPTION_FONT_SIZE, CAPTION_FOOT, CAPTION_WIDTH,
    MAX_NOTE_UNITS, MAX_SCENE_NAME_CHARS, MAX_SCRIPT_SCENES, MIN_TARGET_MS, SCENE_GAP,
    TARGET_MS_PER_WORD, VOICE_TAIL_MS,
};
pub use scene::{
    on_step, scene_cues_at, scene_rate, scene_step_ms, step_ms, Leave, LeaveKind, WipeFrom,
    DEFAULT_STAY_MS, MAX_SCENE_STEP, MAX_STAY_MS, MAX_WAIT_MS, PICTURES_A_SECOND, WIPE_BEATS,
    WIPE_MS,
};
pub use scene::{pictures_to_start, PictureState, PICTURES_AT_ONCE, SCENE_SURROUND};
pub use scene::{speed_factor, BUILD_MS, DROP_MS, GROUP_BUILD_MS, GROW_MS, SCRATCH_MS, SLIDE_MS};
pub use selection::{
    elements_in_lasso, elements_in_marquee, elements_in_marquee_among, handle_local_point,
    hit_handle, marquee_rect, polygon_contains_point, resize_element, rotate_element, rotate_point,
    selection_corners, selection_corners_padded, selection_handle_points, selection_handles,
    simplify_path, HandleKind, HandleLayout, HandlePoint, LassoMode, RESIZE_HANDLES,
};
