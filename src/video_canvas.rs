use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};

use glow::HasContext;

use crate::diag;
use crate::mpv::MpvRenderer;

const VERT_FULLSCREEN: &str = r#"#version 330 core
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_uv = pos * 0.5 + 0.5;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_KAWASE_DOWN: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 FragColor;
uniform sampler2D u_tex;
uniform vec2 u_halfpixel;

void main() {
    vec4 sum = texture(u_tex, v_uv) * 4.0;
    sum += texture(u_tex, v_uv - u_halfpixel);
    sum += texture(u_tex, v_uv + u_halfpixel);
    sum += texture(u_tex, v_uv + vec2(u_halfpixel.x, -u_halfpixel.y));
    sum += texture(u_tex, v_uv - vec2(u_halfpixel.x, -u_halfpixel.y));
    FragColor = sum * 0.125;
}
"#;

const FRAG_KAWASE_UP: &str = r#"#version 330 core
in vec2 v_uv;
out vec4 FragColor;
uniform sampler2D u_tex;
uniform vec2 u_halfpixel;

void main() {
    vec4 sum = texture(u_tex, v_uv + vec2(-u_halfpixel.x * 2.0, 0.0));
    sum += texture(u_tex, v_uv + vec2(-u_halfpixel.x, u_halfpixel.y)) * 2.0;
    sum += texture(u_tex, v_uv + vec2(0.0, u_halfpixel.y * 2.0));
    sum += texture(u_tex, v_uv + vec2(u_halfpixel.x, u_halfpixel.y)) * 2.0;
    sum += texture(u_tex, v_uv + vec2(u_halfpixel.x * 2.0, 0.0));
    sum += texture(u_tex, v_uv + vec2(u_halfpixel.x, -u_halfpixel.y)) * 2.0;
    sum += texture(u_tex, v_uv + vec2(0.0, -u_halfpixel.y * 2.0));
    sum += texture(u_tex, v_uv + vec2(-u_halfpixel.x, -u_halfpixel.y)) * 2.0;
    FragColor = sum / 12.0;
}
"#;

// Light dock-style Kawase blur + macOS Liquid Glass corner magnification & lens refraction.
const FRAG_GLASS_BACKDROP: &str = r#"#version 330 core
out vec4 FragColor;
uniform sampler2D u_blur_tex;
uniform vec4 u_canvas_vp;
uniform vec4 u_panel_vp;
uniform float u_radius;
uniform vec4 u_tint;
uniform float u_opacity;

float rounded_box_sdf(vec2 p, vec2 half_size, float r, out vec2 grad) {
    vec2 b = max(half_size - vec2(r), vec2(0.0));
    vec2 q = abs(p) - b;
    vec2 s = sign(p);
    if (q.x > 0.0 && q.y > 0.0) {
        float len = length(q);
        grad = s * (q / max(len, 0.0001));
        return len - r;
    } else if (q.x > q.y) {
        grad = vec2(s.x, 0.0);
        return q.x - r;
    } else {
        grad = vec2(0.0, s.y);
        return q.y - r;
    }
}

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    vec2 local_px = gl_FragCoord.xy - u_panel_vp.xy;
    vec2 half_size = u_panel_vp.zw * 0.5;
    float r = clamp(u_radius, 0.0, min(half_size.x, half_size.y));

    vec2 grad;
    float dist = rounded_box_sdf(local_px - half_size, half_size, r, grad);
    float edge_alpha = 1.0 - smoothstep(-0.75, 0.75, dist);
    if (edge_alpha <= 0.001) {
        discard;
    }

    vec2 uv = (gl_FragCoord.xy - u_canvas_vp.xy) / max(u_canvas_vp.zw, vec2(1.0));
    vec2 panel_center_uv = (u_panel_vp.xy + half_size - u_canvas_vp.xy) / max(u_canvas_vp.zw, vec2(1.0));
    vec2 from_center = uv - panel_center_uv;

    // Corner magnification & macOS Liquid Glass perimeter lens distortion
    float edge_zone = smoothstep(-24.0, -0.4, dist);
    float corner_factor = clamp(abs(grad.x) * abs(grad.y) * 2.35, 0.0, 1.0);
    float lens = edge_zone * edge_zone * (0.40 + 1.25 * corner_factor);

    // Pull UVs toward panel center (magnification) + refract radially along corner normal
    vec2 uv_mag = uv - from_center * (lens * 0.085) - grad * (lens * 0.020);
    float disp = lens * 0.0030;

    vec2 uv_r = clamp(uv_mag + grad * disp, vec2(0.003), vec2(0.997));
    vec2 uv_g = clamp(uv_mag, vec2(0.003), vec2(0.997));
    vec2 uv_b = clamp(uv_mag - grad * disp, vec2(0.003), vec2(0.997));

    vec3 bg = vec3(
        texture(u_blur_tex, uv_r).r,
        texture(u_blur_tex, uv_g).g,
        texture(u_blur_tex, uv_b).b
    );

    // Clean Cutefish-dock style vibrancy & light translucent tint
    float luma = dot(bg, vec3(0.2126, 0.7152, 0.0722));
    bg = clamp(mix(vec3(luma), bg, 1.22), 0.0, 1.0);

    vec3 glass = mix(bg, u_tint.rgb, u_tint.a);

    // Fresnel specular rim & corner glass glint
    float top_ratio = clamp(local_px.y / max(u_panel_vp.w, 1.0), 0.0, 1.0);
    float surface_sheen = pow(top_ratio, 2.6) * 0.06;
    float directional = clamp(dot(grad, normalize(vec2(-0.30, 0.95))) * 0.5 + 0.5, 0.0, 1.0);
    float rim_highlight = smoothstep(-2.4, -0.45, dist) * (0.10 + 0.30 * pow(directional, 1.5) + 0.10 * corner_factor);
    float inner_caustic = smoothstep(-10.0, -1.5, dist) * (1.0 - smoothstep(-1.5, 0.0, dist)) * (0.04 + 0.06 * corner_factor) * directional;
    float bottom_bevel = smoothstep(-3.0, -0.2, dist) * (1.0 - directional) * 0.10;

    glass += vec3(0.94, 0.97, 1.0) * (surface_sheen + rim_highlight + inner_caustic);
    glass -= vec3(bottom_bevel);

    float grain = (hash12(gl_FragCoord.xy) - 0.5) / 255.0;
    glass = clamp(glass + grain, 0.0, 1.0);

    float alpha = edge_alpha * u_opacity;
    FragColor = vec4(glass * alpha, alpha);
}
"#;

const FRAG_TEX_ROUNDED: &str = r#"#version 330 core
out vec4 FragColor;
uniform sampler2D u_tex;
uniform vec4 u_panel_vp;
uniform float u_canvas_aspect;
uniform float u_radius;
uniform float u_opacity;

float rounded_box_sdf(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - (half_size - vec2(r));
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    vec2 local_px = gl_FragCoord.xy - u_panel_vp.xy;
    vec2 half_size = u_panel_vp.zw * 0.5;
    float r = clamp(u_radius, 0.0, min(half_size.x, half_size.y));
    float dist = rounded_box_sdf(local_px - half_size, half_size, r);
    float edge_alpha = 1.0 - smoothstep(-0.75, 0.75, dist);
    if (edge_alpha <= 0.001) {
        discard;
    }

    vec2 uv = local_px / max(u_panel_vp.zw, vec2(1.0));
    float panel_aspect = u_panel_vp.z / max(u_panel_vp.w, 1.0);
    if (u_canvas_aspect > panel_aspect) {
        float scale = panel_aspect / max(u_canvas_aspect, 0.001);
        uv.x = (uv.x - 0.5) * scale + 0.5;
    } else {
        float scale = u_canvas_aspect / max(panel_aspect, 0.001);
        uv.y = (uv.y - 0.5) * scale + 0.5;
    }
    uv = clamp(uv, vec2(0.001), vec2(0.999));
    vec3 col = texture(u_tex, uv).rgb;
    float alpha = edge_alpha * u_opacity;
    FragColor = vec4(col * alpha, alpha);
}
"#;

struct BlurTarget {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    width: i32,
    height: i32,
}

impl BlurTarget {
    unsafe fn new(gl: &glow::Context, width: i32, height: i32) -> Option<Self> {
        let w = width.max(2);
        let h = height.max(2);
        let tex = unsafe { gl.create_texture().ok()? };
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            let Ok(fbo) = gl.create_framebuffer() else {
                gl.delete_texture(tex);
                return None;
            };
            let prev_fbo = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_from_i32(prev_fbo));

            Some(Self {
                fbo,
                tex,
                width: w,
                height: h,
            })
        }
    }

    unsafe fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.tex);
        }
    }
}

struct BlurSource {
    tex: glow::Texture,
    width: i32,
    height: i32,
}

struct BlurPassLocs {
    tex: Option<glow::UniformLocation>,
    halfpixel: Option<glow::UniformLocation>,
}

struct GlassLocs {
    blur_tex: Option<glow::UniformLocation>,
    canvas_vp: Option<glow::UniformLocation>,
    panel_vp: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
    tint: Option<glow::UniformLocation>,
    opacity: Option<glow::UniformLocation>,
}

struct ThumbLocs {
    tex: Option<glow::UniformLocation>,
    panel_vp: Option<glow::UniformLocation>,
    canvas_aspect: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
    opacity: Option<glow::UniformLocation>,
}

struct BlurPipeline {
    vao: glow::VertexArray,
    prog_down: glow::Program,
    prog_up: glow::Program,
    prog_glass: glow::Program,
    prog_thumb: glow::Program,
    down_locs: BlurPassLocs,
    up_locs: BlurPassLocs,
    glass_locs: GlassLocs,
    thumb_locs: ThumbLocs,
    lv1: Option<BlurTarget>,
    lv2: Option<BlurTarget>,
    src_w: i32,
    src_h: i32,
}

impl BlurPipeline {
    unsafe fn new(gl: &glow::Context) -> Option<Self> {
        let vao = unsafe { gl.create_vertex_array().ok()? };
        let prog_down = unsafe { compile_program(gl, VERT_FULLSCREEN, FRAG_KAWASE_DOWN)? };
        let prog_up = unsafe { compile_program(gl, VERT_FULLSCREEN, FRAG_KAWASE_UP)? };
        let prog_glass = unsafe { compile_program(gl, VERT_FULLSCREEN, FRAG_GLASS_BACKDROP)? };
        let prog_thumb = unsafe { compile_program(gl, VERT_FULLSCREEN, FRAG_TEX_ROUNDED)? };
        let down_locs = unsafe {
            BlurPassLocs {
                tex: gl.get_uniform_location(prog_down, "u_tex"),
                halfpixel: gl.get_uniform_location(prog_down, "u_halfpixel"),
            }
        };
        let up_locs = unsafe {
            BlurPassLocs {
                tex: gl.get_uniform_location(prog_up, "u_tex"),
                halfpixel: gl.get_uniform_location(prog_up, "u_halfpixel"),
            }
        };
        let glass_locs = unsafe {
            GlassLocs {
                blur_tex: gl.get_uniform_location(prog_glass, "u_blur_tex"),
                canvas_vp: gl.get_uniform_location(prog_glass, "u_canvas_vp"),
                panel_vp: gl.get_uniform_location(prog_glass, "u_panel_vp"),
                radius: gl.get_uniform_location(prog_glass, "u_radius"),
                tint: gl.get_uniform_location(prog_glass, "u_tint"),
                opacity: gl.get_uniform_location(prog_glass, "u_opacity"),
            }
        };
        let thumb_locs = unsafe {
            ThumbLocs {
                tex: gl.get_uniform_location(prog_thumb, "u_tex"),
                panel_vp: gl.get_uniform_location(prog_thumb, "u_panel_vp"),
                canvas_aspect: gl.get_uniform_location(prog_thumb, "u_canvas_aspect"),
                radius: gl.get_uniform_location(prog_thumb, "u_radius"),
                opacity: gl.get_uniform_location(prog_thumb, "u_opacity"),
            }
        };
        Some(Self {
            vao,
            prog_down,
            prog_up,
            prog_glass,
            prog_thumb,
            down_locs,
            up_locs,
            glass_locs,
            thumb_locs,
            lv1: None,
            lv2: None,
            src_w: 0,
            src_h: 0,
        })
    }

    unsafe fn ensure_targets(&mut self, gl: &glow::Context, src_w: i32, src_h: i32) {
        if self.src_w == src_w && self.src_h == src_h && self.lv1.is_some() {
            return;
        }
        unsafe {
            self.clear_targets(gl);
            self.lv1 = BlurTarget::new(gl, (src_w / 3).max(2), (src_h / 3).max(2));
            self.lv2 = BlurTarget::new(gl, (src_w / 6).max(2), (src_h / 6).max(2));
        }
        self.src_w = src_w;
        self.src_h = src_h;
    }

    unsafe fn clear_targets(&mut self, gl: &glow::Context) {
        unsafe {
            for target in [self.lv1.take(), self.lv2.take()].into_iter().flatten() {
                target.destroy(gl);
            }
        }
    }

    unsafe fn run_blur(&mut self, gl: &glow::Context, src_tex: glow::Texture, w: i32, h: i32) {
        unsafe {
            self.ensure_targets(gl, w, h);
            let (Some(lv1), Some(lv2)) = (&self.lv1, &self.lv2) else {
                return;
            };

            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);

            // Light Cutefish-dock style blur: 1/3 -> 1/6 -> 1/3 (~55% less fillrate, identical radius)
            self.blit_pass(
                gl,
                self.prog_down,
                &self.down_locs,
                BlurSource {
                    tex: src_tex,
                    width: w,
                    height: h,
                },
                lv1,
                0.50,
            );
            self.blit_pass(
                gl,
                self.prog_down,
                &self.down_locs,
                BlurSource {
                    tex: lv1.tex,
                    width: lv1.width,
                    height: lv1.height,
                },
                lv2,
                0.45,
            );
            self.blit_pass(
                gl,
                self.prog_up,
                &self.up_locs,
                BlurSource {
                    tex: lv2.tex,
                    width: lv2.width,
                    height: lv2.height,
                },
                lv1,
                0.45,
            );
        }
    }

    unsafe fn blit_pass(
        &self,
        gl: &glow::Context,
        prog: glow::Program,
        locs: &BlurPassLocs,
        src: BlurSource,
        dst: &BlurTarget,
        offset_mul: f32,
    ) {
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(dst.fbo));
            gl.viewport(0, 0, dst.width, dst.height);
            gl.use_program(Some(prog));
            gl.bind_texture(glow::TEXTURE_2D, Some(src.tex));
            if let Some(loc) = locs.tex.as_ref() {
                gl.uniform_1_i32(Some(loc), 0);
            }
            if let Some(loc) = locs.halfpixel.as_ref() {
                gl.uniform_2_f32(
                    Some(loc),
                    offset_mul / src.width.max(1) as f32,
                    offset_mul / src.height.max(1) as f32,
                );
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    unsafe fn destroy(&mut self, gl: &glow::Context) {
        unsafe {
            self.clear_targets(gl);
            gl.delete_program(self.prog_down);
            gl.delete_program(self.prog_up);
            gl.delete_program(self.prog_glass);
            gl.delete_program(self.prog_thumb);
            gl.delete_vertex_array(self.vao);
        }
    }
}

pub struct VideoSurface {
    renderer: MpvRenderer,
    fbo: Option<glow::Framebuffer>,
    tex: Option<glow::Texture>,
    width: i32,
    height: i32,
    has_rendered_frame: bool,
    tex_valid: bool,
    blur: Option<BlurPipeline>,
    blur_init_attempted: bool,
    blur_dirty: bool,
    blur_needed: bool,
    gl_logged: bool,
    last_canvas_vp: Option<[f32; 4]>,
}

impl VideoSurface {
    pub fn new(renderer: MpvRenderer) -> Self {
        Self {
            renderer,
            fbo: None,
            tex: None,
            width: 0,
            height: 0,
            has_rendered_frame: false,
            tex_valid: false,
            blur: None,
            blur_init_attempted: false,
            blur_dirty: true,
            blur_needed: true,
            gl_logged: false,
            last_canvas_vp: None,
        }
    }

    pub fn force_redraw(&mut self) {
        self.has_rendered_frame = false;
        self.tex_valid = false;
        self.blur_dirty = true;
    }

    pub fn set_blur_needed(&mut self, needed: bool) {
        self.blur_needed = needed;
    }

    pub fn has_rendered_frame(&self) -> bool {
        self.has_rendered_frame
    }

    pub fn render_viewport(&mut self, gl: &glow::Context, info: &egui::PaintCallbackInfo) {
        let vp = info.viewport_in_pixels();
        if vp.width_px <= 0 || vp.height_px <= 0 {
            return;
        }
        if !self.gl_logged {
            self.gl_logged = true;
            unsafe {
                let vendor = gl.get_parameter_string(glow::VENDOR);
                let renderer = gl.get_parameter_string(glow::RENDERER);
                let version = gl.get_parameter_string(glow::VERSION);
                diag::set_gl_info_once(&vendor, &renderer, &version);
            }
        }

        let frame_dirty = self.renderer.has_pending_frame();

        unsafe {
            let prev_draw_fbo = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            let scissor_was_enabled = gl.is_enabled(glow::SCISSOR_TEST);
            let mut prev_vp = [0_i32; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_vp);

            // Zero-copy fast path: when no blur/HUD needs the texture, render mpv directly
            // to the default framebuffer (0) instead of writing an offscreen FBO + blitting.
            let direct_mode = !self.blur_needed
                && prev_draw_fbo == 0
                && vp.left_px == 0
                && vp.from_bottom_px == 0;

            if direct_mode {
                if scissor_was_enabled {
                    gl.disable(glow::SCISSOR_TEST);
                }
                gl.viewport(0, 0, vp.width_px, vp.height_px);
                self.renderer
                    .render_to_fbo(0, vp.width_px, vp.height_px, true);
                self.has_rendered_frame = true;
                self.tex_valid = false;
                self.blur_dirty = true;

                gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
                if scissor_was_enabled {
                    gl.enable(glow::SCISSOR_TEST);
                }
                self.last_canvas_vp = Some([0.0, 0.0, vp.width_px as f32, vp.height_px as f32]);
                return;
            }

            let resized =
                self.width != vp.width_px || self.height != vp.height_px || self.fbo.is_none();
            if resized {
                self.ensure_fbo(gl, vp.width_px, vp.height_px);
                self.tex_valid = false;
                self.blur_dirty = true;
            }

            let (Some(fbo), Some(tex)) = (self.fbo, self.tex) else {
                return;
            };

            if self.blur_needed && !self.blur_init_attempted {
                self.blur_init_attempted = true;
                self.blur = BlurPipeline::new(gl);
            }

            let prev_read_fbo = gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING);
            let prev_prog = gl.get_parameter_i32(glow::CURRENT_PROGRAM);
            let prev_vao = gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING);
            let prev_active_tex = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
            gl.active_texture(glow::TEXTURE0);
            let prev_tex2d = gl.get_parameter_i32(glow::TEXTURE_BINDING_2D);
            let prev_blend = gl.is_enabled(glow::BLEND);

            if !self.tex_valid || frame_dirty || resized || !self.has_rendered_frame {
                if scissor_was_enabled {
                    gl.disable(glow::SCISSOR_TEST);
                }
                gl.viewport(0, 0, vp.width_px, vp.height_px);
                self.renderer
                    .render_to_fbo(fbo.0.get() as i32, vp.width_px, vp.height_px, true);
                self.has_rendered_frame = true;
                self.tex_valid = true;
                self.blur_dirty = true;
            }

            if self.blur_needed
                && self.blur_dirty
                && let Some(blur) = self.blur.as_mut()
            {
                blur.run_blur(gl, tex, vp.width_px, vp.height_px);
                self.blur_dirty = false;
            }

            if scissor_was_enabled {
                gl.enable(glow::SCISSOR_TEST);
            }
            let clip = info.clip_rect_in_pixels();
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );

            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, fbo_from_i32(prev_draw_fbo));
            gl.blit_framebuffer(
                0,
                0,
                vp.width_px,
                vp.height_px,
                vp.left_px,
                vp.from_bottom_px,
                vp.left_px + vp.width_px,
                vp.from_bottom_px + vp.height_px,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );

            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, fbo_from_i32(prev_read_fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, fbo_from_i32(prev_draw_fbo));
            gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
            gl.use_program(prog_from_i32(prev_prog));
            gl.bind_vertex_array(vao_from_i32(prev_vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, tex_from_i32(prev_tex2d));
            gl.active_texture(prev_active_tex as u32);
            if prev_blend {
                gl.enable(glow::BLEND);
            } else {
                gl.disable(glow::BLEND);
            }
            if !scissor_was_enabled {
                gl.disable(glow::SCISSOR_TEST);
            }
        }

        self.last_canvas_vp = Some([
            vp.left_px as f32,
            vp.from_bottom_px as f32,
            vp.width_px as f32,
            vp.height_px as f32,
        ]);
    }

    pub fn render_glass_backdrop(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        corner_radius_pts: f32,
        tint: [f32; 4],
        opacity: f32,
    ) {
        let (Some(canvas_vp), Some(blur)) = (self.last_canvas_vp, self.blur.as_ref()) else {
            return;
        };
        let Some(out_blur) = blur.lv1.as_ref() else {
            return;
        };
        let vp = info.viewport_in_pixels();
        if vp.width_px <= 0 || vp.height_px <= 0 || opacity <= 0.01 {
            return;
        }

        unsafe {
            let prev_prog = gl.get_parameter_i32(glow::CURRENT_PROGRAM);
            let prev_vao = gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING);
            let prev_active_tex = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
            gl.active_texture(glow::TEXTURE0);
            let prev_tex2d = gl.get_parameter_i32(glow::TEXTURE_BINDING_2D);
            let prev_blend = gl.is_enabled(glow::BLEND);
            let prev_src_rgb = gl.get_parameter_i32(glow::BLEND_SRC_RGB);
            let prev_dst_rgb = gl.get_parameter_i32(glow::BLEND_DST_RGB);
            let prev_src_alpha = gl.get_parameter_i32(glow::BLEND_SRC_ALPHA);
            let prev_dst_alpha = gl.get_parameter_i32(glow::BLEND_DST_ALPHA);
            let scissor_was_enabled = gl.is_enabled(glow::SCISSOR_TEST);
            let mut prev_vp = [0_i32; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_vp);

            gl.enable(glow::SCISSOR_TEST);
            let clip = info.clip_rect_in_pixels();
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
            gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );

            gl.use_program(Some(blur.prog_glass));
            gl.bind_vertex_array(Some(blur.vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(out_blur.tex));

            let locs = &blur.glass_locs;
            if let Some(loc) = locs.blur_tex.as_ref() {
                gl.uniform_1_i32(Some(loc), 0);
            }
            if let Some(loc) = locs.canvas_vp.as_ref() {
                gl.uniform_4_f32(
                    Some(loc),
                    canvas_vp[0],
                    canvas_vp[1],
                    canvas_vp[2],
                    canvas_vp[3],
                );
            }
            if let Some(loc) = locs.panel_vp.as_ref() {
                gl.uniform_4_f32(
                    Some(loc),
                    vp.left_px as f32,
                    vp.from_bottom_px as f32,
                    vp.width_px as f32,
                    vp.height_px as f32,
                );
            }
            if let Some(loc) = locs.radius.as_ref() {
                gl.uniform_1_f32(Some(loc), corner_radius_pts * info.pixels_per_point);
            }
            if let Some(loc) = locs.tint.as_ref() {
                gl.uniform_4_f32(Some(loc), tint[0], tint[1], tint[2], tint[3]);
            }
            if let Some(loc) = locs.opacity.as_ref() {
                gl.uniform_1_f32(Some(loc), opacity);
            }

            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
            gl.use_program(prog_from_i32(prev_prog));
            gl.bind_vertex_array(vao_from_i32(prev_vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, tex_from_i32(prev_tex2d));
            gl.active_texture(prev_active_tex as u32);
            gl.blend_func_separate(
                prev_src_rgb as u32,
                prev_dst_rgb as u32,
                prev_src_alpha as u32,
                prev_dst_alpha as u32,
            );
            if !prev_blend {
                gl.disable(glow::BLEND);
            }
            if !scissor_was_enabled {
                gl.disable(glow::SCISSOR_TEST);
            }
        }
    }

    pub fn render_video_thumbnail(
        &self,
        gl: &glow::Context,
        info: &egui::PaintCallbackInfo,
        corner_radius_pts: f32,
        opacity: f32,
    ) {
        let (Some(tex), Some(blur)) = (self.tex, self.blur.as_ref()) else {
            return;
        };
        let vp = info.viewport_in_pixels();
        if vp.width_px <= 0 || vp.height_px <= 0 || opacity <= 0.01 {
            return;
        }
        let canvas_aspect = self
            .last_canvas_vp
            .map(|c| c[2] / c[3].max(1.0))
            .unwrap_or(16.0 / 9.0);

        unsafe {
            let prev_prog = gl.get_parameter_i32(glow::CURRENT_PROGRAM);
            let prev_vao = gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING);
            let prev_active_tex = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
            gl.active_texture(glow::TEXTURE0);
            let prev_tex2d = gl.get_parameter_i32(glow::TEXTURE_BINDING_2D);
            let prev_blend = gl.is_enabled(glow::BLEND);
            let prev_src_rgb = gl.get_parameter_i32(glow::BLEND_SRC_RGB);
            let prev_dst_rgb = gl.get_parameter_i32(glow::BLEND_DST_RGB);
            let prev_src_alpha = gl.get_parameter_i32(glow::BLEND_SRC_ALPHA);
            let prev_dst_alpha = gl.get_parameter_i32(glow::BLEND_DST_ALPHA);
            let scissor_was_enabled = gl.is_enabled(glow::SCISSOR_TEST);
            let mut prev_vp = [0_i32; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_vp);

            gl.enable(glow::SCISSOR_TEST);
            let clip = info.clip_rect_in_pixels();
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
            gl.viewport(vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );

            gl.use_program(Some(blur.prog_thumb));
            gl.bind_vertex_array(Some(blur.vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));

            let locs = &blur.thumb_locs;
            if let Some(loc) = locs.tex.as_ref() {
                gl.uniform_1_i32(Some(loc), 0);
            }
            if let Some(loc) = locs.panel_vp.as_ref() {
                gl.uniform_4_f32(
                    Some(loc),
                    vp.left_px as f32,
                    vp.from_bottom_px as f32,
                    vp.width_px as f32,
                    vp.height_px as f32,
                );
            }
            if let Some(loc) = locs.canvas_aspect.as_ref() {
                gl.uniform_1_f32(Some(loc), canvas_aspect);
            }
            if let Some(loc) = locs.radius.as_ref() {
                gl.uniform_1_f32(Some(loc), corner_radius_pts * info.pixels_per_point);
            }
            if let Some(loc) = locs.opacity.as_ref() {
                gl.uniform_1_f32(Some(loc), opacity);
            }

            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
            gl.use_program(prog_from_i32(prev_prog));
            gl.bind_vertex_array(vao_from_i32(prev_vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, tex_from_i32(prev_tex2d));
            gl.active_texture(prev_active_tex as u32);
            gl.blend_func_separate(
                prev_src_rgb as u32,
                prev_dst_rgb as u32,
                prev_src_alpha as u32,
                prev_dst_alpha as u32,
            );
            if !prev_blend {
                gl.disable(glow::BLEND);
            }
            if !scissor_was_enabled {
                gl.disable(glow::SCISSOR_TEST);
            }
        }
    }

    fn ensure_fbo(&mut self, gl: &glow::Context, width: i32, height: i32) {
        unsafe {
            if let Some(old_fbo) = self.fbo.take() {
                gl.delete_framebuffer(old_fbo);
            }
            if let Some(old_tex) = self.tex.take() {
                gl.delete_texture(old_tex);
            }

            let Ok(tex) = gl.create_texture() else {
                return;
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                width,
                height,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            let Ok(fbo) = gl.create_framebuffer() else {
                gl.delete_texture(tex);
                return;
            };
            let prev_fbo = gl.get_parameter_i32(glow::FRAMEBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, fbo_from_i32(prev_fbo));

            self.fbo = Some(fbo);
            self.tex = Some(tex);
            self.width = width;
            self.height = height;
        }
    }

    pub fn destroy(&mut self, gl: Option<&glow::Context>) {
        if let Some(gl) = gl {
            unsafe {
                if let Some(mut blur) = self.blur.take() {
                    blur.destroy(gl);
                }
                if let Some(fbo) = self.fbo.take() {
                    gl.delete_framebuffer(fbo);
                }
                if let Some(tex) = self.tex.take() {
                    gl.delete_texture(tex);
                }
            }
        }
        self.renderer.destroy();
    }
}

unsafe fn compile_program(
    gl: &glow::Context,
    vert_src: &str,
    frag_src: &str,
) -> Option<glow::Program> {
    unsafe {
        let vs = gl.create_shader(glow::VERTEX_SHADER).ok()?;
        gl.shader_source(vs, vert_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            diag::log("ERROR", &format!("Vertex shader compile failed: {log}"));
            gl.delete_shader(vs);
            return None;
        }

        let fs = gl.create_shader(glow::FRAGMENT_SHADER).ok()?;
        gl.shader_source(fs, frag_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            diag::log("ERROR", &format!("Fragment shader compile failed: {log}"));
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            return None;
        }

        let prog = gl.create_program().ok()?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(prog) {
            let log = gl.get_program_info_log(prog);
            diag::log("ERROR", &format!("Shader program link failed: {log}"));
            gl.delete_program(prog);
            return None;
        }
        Some(prog)
    }
}

fn fbo_from_i32(id: i32) -> Option<glow::Framebuffer> {
    if id > 0 {
        NonZeroU32::new(id as u32).map(glow::NativeFramebuffer)
    } else {
        None
    }
}

fn prog_from_i32(id: i32) -> Option<glow::Program> {
    if id > 0 {
        NonZeroU32::new(id as u32).map(glow::NativeProgram)
    } else {
        None
    }
}

fn vao_from_i32(id: i32) -> Option<glow::VertexArray> {
    if id > 0 {
        NonZeroU32::new(id as u32).map(glow::NativeVertexArray)
    } else {
        None
    }
}

fn tex_from_i32(id: i32) -> Option<glow::Texture> {
    if id > 0 {
        NonZeroU32::new(id as u32).map(glow::NativeTexture)
    } else {
        None
    }
}

pub fn make_paint_callback(
    rect: egui::Rect,
    surface: Arc<Mutex<Option<VideoSurface>>>,
) -> egui::PaintCallback {
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        if let Ok(mut guard) = surface.lock()
            && let Some(surf) = guard.as_mut()
        {
            surf.render_viewport(painter.gl(), &info);
        }
    });
    egui::PaintCallback {
        rect,
        callback: Arc::new(cb),
    }
}

pub fn make_glass_backdrop_callback(
    rect: egui::Rect,
    corner_radius_pts: f32,
    tint: [f32; 4],
    opacity: f32,
    surface: Arc<Mutex<Option<VideoSurface>>>,
) -> egui::PaintCallback {
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        if let Ok(guard) = surface.lock()
            && let Some(surf) = guard.as_ref()
        {
            surf.render_glass_backdrop(painter.gl(), &info, corner_radius_pts, tint, opacity);
        }
    });
    egui::PaintCallback {
        rect,
        callback: Arc::new(cb),
    }
}

pub fn make_video_thumb_callback(
    rect: egui::Rect,
    corner_radius_pts: f32,
    opacity: f32,
    surface: Arc<Mutex<Option<VideoSurface>>>,
) -> egui::PaintCallback {
    let cb = egui_glow::CallbackFn::new(move |info, painter| {
        if let Ok(guard) = surface.lock()
            && let Some(surf) = guard.as_ref()
        {
            surf.render_video_thumbnail(painter.gl(), &info, corner_radius_pts, opacity);
        }
    });
    egui::PaintCallback {
        rect,
        callback: Arc::new(cb),
    }
}
