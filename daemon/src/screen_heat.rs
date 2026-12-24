//! Coarse heat grid from the desktop capture. The picture is sampled on the
//! GPU. After the present fence the CPU copies cell heats for placement, and
//! reads luma, cb, and cr into a `CellField` other threads can take. It does
//! not write the mapped buffer. Placement sees only the heat grid. A second
//! mapped buffer keeps `text`, `color`, and `edge` from the same dispatch.
//! A highlight cell is not a special case for dirty rectangles: the shader
//! already froze it, so it is simply not dirty.

use crate::placement::{HeatGrid, OBSERVE_PX};
use crate::screen_patch::CaptureView;
use crate::vulkan::VulkanContext;
use ash::vk;
use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::{Arc, Mutex};

const COMP_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_heat.comp.spv"));
const SEAT_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/screen_heat_seat.comp.spv"));

const CELL_PX: u32 = 40;
const MAX_COLS: u32 = 192;
const MAX_ROWS: u32 = 108;
const MAX_CELLS: u32 = MAX_COLS * MAX_ROWS;
/// One vec4 past the cells. The seat shader eases the iris opening here.
/// Three more vec4s are highlight rects (x, y, w, h in heat, luma, cb, cr).
/// The CPU copy never reads any of them.
const SEAT_INDEX: u32 = MAX_CELLS;
const MARK_SLOTS: u32 = 3;
const MARK0: u32 = SEAT_INDEX + 1;
const _: () = assert!(SEAT_INDEX == 192 * 108);
const _: () = assert!(MARK0 == 192 * 108 + 1);

/// Tunable from here. The shader reads them as push constants.
const W_TEXT: f32 = 1.0;
/// Left at zero. A highlight with nothing written in it must not outrank
/// real text, and raising this would do that. The term stays in the shader.
const W_SELECT: f32 = 0.0;
/// Measured, and kept, so a later actor can use window lines as
/// scaffolding. Barely weighed here: a framed empty box should still
/// be a place to sit.
const W_EDGE: f32 = 0.04;
const W_COLOR: f32 = 0.18;
const W_MOTION: f32 = 1.2;
/// Letters changing in a cell that already looks like text. The mean
/// brightness barely moves when grey type is rewritten, so this is the
/// term that makes a live paragraph the hot end of the field.
const W_CHANGING: f32 = 8.0;
/// Highlight interior. One text weight, written over the shader's 0.
/// A disc on the bar feels that mild heat and leaves. A quiet corner stays
/// cooler, so the bar does not outrank the page.
const W_MARK_HOT: f32 = 1.0;
/// Pixels outside the rect that still count with the highlight, at text weight.
const MARK_MARGIN_PX: f32 = 12.0;

#[repr(C)]
struct HeatPush {
    screen_size: [f32; 2],
    cell_size: f32,
    y_invert: f32,
    cols: u32,
    rows: u32,
    have_prev: u32,
    _pad: u32,
    weights0: [f32; 4],
    weights1: [f32; 4],
    mask_a: [f32; 4],
    mask_b: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<HeatPush>() == 96);
const _: () = assert!(std::mem::offset_of!(HeatPush, weights0) == 32);
const _: () = assert!(std::mem::offset_of!(HeatPush, mask_a) == 64);
const _: () = assert!(std::mem::offset_of!(HeatPush, mask_b) == 80);

struct Written {
    cols: u32,
    rows: u32,
    cell_px: u32,
    screen_w: u32,
    screen_h: u32,
    mask_a: (i32, i32),
    mask_b: (i32, i32),
    disc_a: i32,
    disc_b: i32,
    /// Rects the dispatch masked. The stamp uses these, not a later set.
    marks: [[f32; 4]; 3],
}

pub struct ScreenHeat {
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    seat_pipeline: vk::Pipeline,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    /// Same buffer, fragment-readable, for the iris opening.
    lens_set_layout: vk::DescriptorSetLayout,
    lens_set: vk::DescriptorSet,
    sampler: vk::Sampler,
    buf: vk::Buffer,
    mem: vk::DeviceMemory,
    ptr: *mut f32,
    /// `text`, `color`, `edge` for `cols * rows` cells. Not the seat or the marks.
    terms_buf: vk::Buffer,
    terms_mem: vk::DeviceMemory,
    terms_ptr: *mut f32,
    /// `PRESENCE_PICTURES=1`. The buffer is written either way. The proposer is not.
    pictures: bool,
    disc: (i32, i32),
    prev_disc: (i32, i32),
    disc_px: i32,
    prev_disc_px: i32,
    /// Up to three highlight rects in screen pixels. Zero width means none.
    marks: [[f32; 4]; 3],
    have_prev: bool,
    cols: u32,
    rows: u32,
    cell_px: u32,
    written: Option<Written>,
    ready: Option<HeatGrid>,
    logged: bool,
    logged_fail: bool,
    /// Published cells and the shape of the last grid this collect read.
    fields: FieldMemory,
}

impl ScreenHeat {
    pub fn new(vk: &VulkanContext) -> Result<Self, String> {
        let device = &vk.device;
        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
            vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
        ];
        let dsl_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let set_layout = unsafe { device.create_descriptor_set_layout(&dsl_info, None) }
            .map_err(|e| format!("heat set layout: {e:?}"))?;
        let pool_sizes = [
            vk::DescriptorPoolSize { ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER, descriptor_count: 1 },
            // Heat cells, the lens view of that buffer, and the picture terms.
            vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: 3 },
        ];
        let pool_info = vk::DescriptorPoolCreateInfo::default().max_sets(2).pool_sizes(&pool_sizes);
        let pool = unsafe { device.create_descriptor_pool(&pool_info, None) }
            .map_err(|e| format!("heat pool: {e:?}"))?;
        let layouts = [set_layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layouts);
        let set = unsafe { device.allocate_descriptor_sets(&alloc_info) }
            .map_err(|e| format!("heat set: {e:?}"))?[0];

        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        let sampler = unsafe { device.create_sampler(&sampler_info, None) }
            .map_err(|e| format!("heat sampler: {e:?}"))?;

        let slots = (MAX_CELLS + 1 + MARK_SLOTS) as vk::DeviceSize;
        let bytes = slots * std::mem::size_of::<[f32; 4]>() as vk::DeviceSize;
        let buf_info = vk::BufferCreateInfo::default()
            .size(bytes)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buf = unsafe { device.create_buffer(&buf_info, None) }.map_err(|e| format!("heat buffer: {e:?}"))?;
        let req = unsafe { device.get_buffer_memory_requirements(buf) };
        let mem = alloc(vk, req, vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT)?;
        unsafe { device.bind_buffer_memory(buf, mem, 0) }.map_err(|e| format!("heat buffer bind: {e:?}"))?;
        let ptr = unsafe { device.map_memory(mem, 0, bytes, vk::MemoryMapFlags::empty()) }
            .map_err(|e| format!("heat buffer map: {e:?}"))? as *mut f32;
        unsafe { std::ptr::write_bytes(ptr, 0, (MAX_CELLS as usize + 1 + MARK_SLOTS as usize) * 4) };

        let term_bytes = (MAX_CELLS as vk::DeviceSize) * std::mem::size_of::<[f32; 4]>() as vk::DeviceSize;
        let term_info = vk::BufferCreateInfo::default()
            .size(term_bytes)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let terms_buf = unsafe { device.create_buffer(&term_info, None) }.map_err(|e| format!("picture terms buffer: {e:?}"))?;
        let term_req = unsafe { device.get_buffer_memory_requirements(terms_buf) };
        let terms_mem = alloc(vk, term_req, vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT)?;
        unsafe { device.bind_buffer_memory(terms_buf, terms_mem, 0) }.map_err(|e| format!("picture terms bind: {e:?}"))?;
        let terms_ptr = unsafe { device.map_memory(terms_mem, 0, term_bytes, vk::MemoryMapFlags::empty()) }
            .map_err(|e| format!("picture terms map: {e:?}"))? as *mut f32;
        unsafe { std::ptr::write_bytes(terms_ptr, 0, MAX_CELLS as usize * 4) };

        let lens_binding = vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        let lens_dsl = vk::DescriptorSetLayoutCreateInfo::default().bindings(std::slice::from_ref(&lens_binding));
        let lens_set_layout = unsafe { device.create_descriptor_set_layout(&lens_dsl, None) }
            .map_err(|e| format!("heat lens set layout: {e:?}"))?;
        let lens_layouts = [lens_set_layout];
        let lens_alloc = vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&lens_layouts);
        let lens_set = unsafe { device.allocate_descriptor_sets(&lens_alloc) }
            .map_err(|e| format!("heat lens set: {e:?}"))?[0];
        let lens_buf = [vk::DescriptorBufferInfo::default().buffer(buf).offset(0).range(bytes)];
        let lens_write = vk::WriteDescriptorSet::default()
            .dst_set(lens_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .buffer_info(&lens_buf);
        unsafe { device.update_descriptor_sets(&[lens_write], &[]) };

        let buf_info = [vk::DescriptorBufferInfo::default().buffer(buf).offset(0).range(bytes)];
        let term_info = [vk::DescriptorBufferInfo::default().buffer(terms_buf).offset(0).range(term_bytes)];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&buf_info),
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&term_info),
        ];
        unsafe { device.update_descriptor_sets(&writes, &[]) };

        let push = vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(std::mem::size_of::<HeatPush>() as u32);
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&layouts)
            .push_constant_ranges(std::slice::from_ref(&push));
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None) }
            .map_err(|e| format!("heat pipeline layout: {e:?}"))?;
        let code = ash::util::read_spv(&mut std::io::Cursor::new(COMP_SPV)).map_err(|e| format!("heat spirv: {e}"))?;
        let module_info = vk::ShaderModuleCreateInfo::default().code(&code);
        let module = unsafe { device.create_shader_module(&module_info, None) }
            .map_err(|e| format!("heat module: {e:?}"))?;
        let entry = CStr::from_bytes_with_nul(b"main\0").unwrap();
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(entry);
        let create = vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout);
        let pipeline = unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &[create], None) }
            .map_err(|(_, e)| format!("heat pipeline: {e:?}"))?[0];
        unsafe { device.destroy_shader_module(module, None) };

        let seat_code = ash::util::read_spv(&mut std::io::Cursor::new(SEAT_SPV)).map_err(|e| format!("heat seat spirv: {e}"))?;
        let seat_module = unsafe { device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&seat_code), None) }
            .map_err(|e| format!("heat seat module: {e:?}"))?;
        let seat_stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(seat_module)
            .name(entry);
        let seat_create = vk::ComputePipelineCreateInfo::default().stage(seat_stage).layout(layout);
        let seat_pipeline = unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &[seat_create], None) }
            .map_err(|(_, e)| format!("heat seat pipeline: {e:?}"))?[0];
        unsafe { device.destroy_shader_module(seat_module, None) };

        Ok(Self {
            layout,
            pipeline,
            seat_pipeline,
            set_layout,
            pool,
            set,
            lens_set_layout,
            lens_set,
            sampler,
            buf,
            mem,
            ptr,
            terms_buf,
            terms_mem,
            terms_ptr,
            pictures: pictures_choice(std::env::var("PRESENCE_PICTURES").ok().as_deref()),
            disc: (0, 0),
            prev_disc: (0, 0),
            disc_px: OBSERVE_PX,
            prev_disc_px: OBSERVE_PX,
            marks: [[0.0; 4]; 3],
            have_prev: false,
            cols: 0,
            rows: 0,
            cell_px: CELL_PX,
            written: None,
            ready: None,
            logged: false,
            logged_fail: false,
            fields: FieldMemory::new(),
        })
    }

    pub fn set_disc(&mut self, x: i32, y: i32, side: i32) {
        self.disc = (x, y);
        self.disc_px = side.max(1);
    }

    /// Screen-pixel rects of marks that are showing. A width of 0 is none.
    /// The shader still masks the interior so the tint is not measured. The
    /// copy stamps heat from the rects that dispatch used. These are not the
    /// disc size: the seat window still comes from `mask_a.z`.
    pub fn set_marks(&mut self, marks: [[f32; 4]; 3]) {
        self.marks = marks;
    }

    /// Copy the grid the previous dispatch wrote. Call after the fence for
    /// that command buffer has signaled, and before the next dispatch.
    /// `engine_frame` is `GlassStamp.frame` at this collect. The signature
    /// line is this grid against the field it replaces.
    pub fn collect(&mut self, engine_frame: u64) {
        let Some(written) = self.written.take() else {
            // This present has no finished dispatch. Leave the published field,
            // so the next real collect still has a pair. A capture tick that
            // only advances the counter leaves that field too.
            return;
        };
        let discs = [(written.mask_a, written.disc_a), (written.mask_b, written.disc_b)];
        let sampled_ns = crate::monotonic_ns();
        let count = (written.cols * written.rows) as usize;
        let mut heat = Vec::with_capacity(count);
        let mut cells = Vec::with_capacity(count);
        let mut terms = Vec::with_capacity(count);
        unsafe {
            for i in 0..count {
                let base = self.ptr.add(i * 4);
                heat.push(*base);
                cells.push(CellSample {
                    luma: *base.add(1),
                    cb: *base.add(2),
                    cr: *base.add(3),
                });
                let term = self.terms_ptr.add(i * 4);
                terms.push(PictureTerm {
                    text: *term,
                    color: *term.add(1),
                    edge: *term.add(2),
                });
            }
        }
        if !self.logged {
            eprintln!(
                "[placement] heat grid {}x{} cell {}px",
                written.cols, written.rows, written.cell_px
            );
            self.logged = true;
        }
        stamp_visible_marks(
            &mut heat,
            written.cols,
            written.rows,
            written.cell_px,
            &written.marks,
            &[(written.mask_a, written.disc_a), (written.mask_b, written.disc_b)],
        );
        let delta = self.fields.observe(GridSample {
            engine_frame,
            sampled_ns,
            cols: written.cols,
            rows: written.rows,
            cell_px: written.cell_px,
            screen_w: written.screen_w,
            screen_h: written.screen_h,
            cells,
            terms,
        });
        let bytes = (written.cols as u64) * (written.rows as u64) * 16;
        eprintln!("{}", heat_log_line(engine_frame, written.cols, written.rows, &delta, bytes));
        if let Some(line) = self.fields.note_pictures(self.pictures, &discs) {
            eprintln!("{line}");
        }
        self.ready = Some(HeatGrid {
            cols: written.cols,
            rows: written.rows,
            cell_px: written.cell_px,
            screen_w: written.screen_w,
            screen_h: written.screen_h,
            heat,
            mask_a: written.mask_a,
            mask_b: written.mask_b,
            disc_a: written.disc_a,
            disc_b: written.disc_b,
        });
    }

    pub fn take(&mut self) -> Option<HeatGrid> {
        self.ready.take()
    }

    /// Sample `view` into the grid. The image is already in
    /// `SHADER_READ_ONLY_OPTIMAL` (or the transition is earlier in this
    /// command buffer). One failure is logged; the layer simply stays put.
    pub fn record(&mut self, device: &ash::Device, cmd: vk::CommandBuffer, view: &CaptureView) -> Result<(), String> {
        if view.width == 0 || view.height == 0 {
            self.invalidate_field();
            return Ok(());
        }
        let (cols, rows, cell) = grid_shape(view.width, view.height);
        if cols != self.cols || rows != self.rows || cell != self.cell_px {
            self.have_prev = false;
        }
        self.cols = cols;
        self.rows = rows;
        self.cell_px = cell;

        let image_info = [vk::DescriptorImageInfo::default()
            .sampler(self.sampler)
            .image_view(view.view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(&image_info);
        unsafe { device.update_descriptor_sets(&[write], &[]) };

        let mask_a = self.disc;
        let mask_b = if self.have_prev { self.prev_disc } else { self.disc };
        let side_a = self.disc_px.max(1);
        let side_b = if self.have_prev { self.prev_disc_px.max(1) } else { side_a };
        let push = HeatPush {
            screen_size: [view.width as f32, view.height as f32],
            cell_size: cell as f32,
            y_invert: if view.y_invert { 1.0 } else { 0.0 },
            cols,
            rows,
            have_prev: if self.have_prev { 1 } else { 0 },
            _pad: 0,
            weights0: [W_TEXT, W_SELECT, W_EDGE, W_COLOR],
            weights1: [W_MOTION, W_CHANGING, 0.0, 0.0],
            mask_a: [mask_a.0 as f32, mask_a.1 as f32, side_a as f32, side_a as f32],
            mask_b: [mask_b.0 as f32, mask_b.1 as f32, side_b as f32, side_b as f32],
        };
        unsafe {
            for (i, rect) in self.marks.iter().enumerate() {
                let base = (MARK0 as usize + i) * 4;
                *self.ptr.add(base) = rect[0];
                *self.ptr.add(base + 1) = rect[1];
                *self.ptr.add(base + 2) = rect[2];
                *self.ptr.add(base + 3) = rect[3];
            }
            let host_barrier = vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::HOST_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ)
                .buffer(self.buf)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::HOST,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[host_barrier],
                &[],
            );
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            device.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[self.set], &[]);
            device.cmd_push_constants(
                cmd,
                self.layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                std::slice::from_raw_parts((&push as *const HeatPush).cast::<u8>(), std::mem::size_of::<HeatPush>()),
            );
            device.cmd_dispatch(cmd, (cols + 7) / 8, (rows + 7) / 8, 1);
            let seat_barrier = vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE)
                .buffer(self.buf)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[seat_barrier],
                &[],
            );
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.seat_pipeline);
            device.cmd_dispatch(cmd, 1, 1, 1);
            let barrier = vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)
                .buffer(self.buf)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            let terms_barrier = vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)
                .buffer(self.terms_buf)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &[barrier, terms_barrier],
                &[],
            );
        }
        self.prev_disc = mask_a;
        self.prev_disc_px = side_a;
        self.have_prev = true;
        self.written = Some(Written {
            cols,
            rows,
            cell_px: cell,
            screen_w: view.width,
            screen_h: view.height,
            mask_a,
            mask_b,
            disc_a: side_a,
            disc_b: side_b,
            marks: self.marks,
        });
        Ok(())
    }

    pub fn note_failure(&mut self, err: &str) {
        if !self.logged_fail {
            eprintln!("[placement] heat dispatch failed: {err}");
            self.logged_fail = true;
        }
        self.invalidate_field();
    }

    /// Drop the published field. A failed dispatch and a capture with no grid
    /// both land here. The last shape is kept, so the next same-shape grid
    /// publishes again instead of looking like a resize.
    pub fn invalidate_field(&self) {
        self.fields.invalidate();
    }

    /// The capture counter is about to move. The published field stays the
    /// collect that stored it. `engine_frame` and `sampled_ns` are not moved
    /// onto the frame that is about to increment.
    pub fn note_frame_advanced(&self) {}

    /// The slot the sampler reads. The overlay thread is the only writer.
    pub fn field_slot(&self) -> Arc<CellFieldSlot> {
        self.fields.share()
    }

    pub fn lens_set_layout(&self) -> vk::DescriptorSetLayout {
        self.lens_set_layout
    }

    pub fn lens_set(&self) -> vk::DescriptorSet {
        self.lens_set
    }

    pub fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.seat_pipeline, None);
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.layout, None);
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_descriptor_set_layout(self.lens_set_layout, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            device.destroy_sampler(self.sampler, None);
            device.unmap_memory(self.mem);
            device.destroy_buffer(self.buf, None);
            device.free_memory(self.mem, None);
            device.unmap_memory(self.terms_mem);
            device.destroy_buffer(self.terms_buf, None);
            device.free_memory(self.terms_mem, None);
        }
    }
}

fn grid_shape(w: u32, h: u32) -> (u32, u32, u32) {
    let mut cell = CELL_PX.max(1);
    let mut cols = div_up(w, cell);
    let mut rows = div_up(h, cell);
    if cols > MAX_COLS || rows > MAX_ROWS {
        cell = div_up(w, MAX_COLS).max(div_up(h, MAX_ROWS)).max(1);
        cols = div_up(w, cell).min(MAX_COLS);
        rows = div_up(h, cell).min(MAX_ROWS);
    }
    (cols.max(1), rows.max(1), cell)
}

fn div_up(n: u32, d: u32) -> u32 {
    n.saturating_add(d - 1) / d.max(1)
}

/// One cell's signature. `cb` is the shader's crossing value plus 10, not chroma.
#[derive(Clone, Copy)]
pub(crate) struct CellSample {
    pub(crate) luma: f32,
    pub(crate) cb: f32,
    pub(crate) cr: f32,
}

struct SigDelta {
    measured: u32,
    masked: u32,
    sig_any: f32,
    sig25: f32,
    sig100: f32,
    motion25: f32,
    baseline: bool,
}

/// Diff two cell grids. An empty `prev`, or a different length, is a baseline:
/// measured cells are counted and every fraction is 0.
fn sig_delta(prev: &[CellSample], curr: &[CellSample], cols: u32, rows: u32) -> SigDelta {
    let expect = (cols as usize).saturating_mul(rows as usize);
    let mut measured = 0u32;
    let mut masked = 0u32;
    for cell in curr.iter().take(expect) {
        if cell.luma < 0.0 {
            masked += 1;
        } else {
            measured += 1;
        }
    }
    let baseline = prev.is_empty() || prev.len() != curr.len() || curr.len() != expect;
    if baseline || measured == 0 {
        return SigDelta {
            measured,
            masked,
            sig_any: 0.0,
            sig25: 0.0,
            sig100: 0.0,
            motion25: 0.0,
            baseline,
        };
    }
    let mut any = 0u32;
    let mut at25 = 0u32;
    let mut at100 = 0u32;
    let mut motion = 0u32;
    for (before, cell) in prev.iter().zip(curr.iter()) {
        if cell.luma < 0.0 {
            continue;
        }
        if before.cb > 5.0 && cell.cb > 5.0 {
            let structure = ((cell.cb - before.cb).abs() * 12.0).min(1.0);
            if structure > 0.0 {
                any += 1;
            }
            if structure >= 0.25 {
                at25 += 1;
            }
            if structure >= 1.0 {
                at100 += 1;
            }
        }
        if before.luma >= 0.0 {
            let moved = (((cell.luma - before.luma).abs() + (cell.cr - before.cr).abs()) * 1.5).min(1.0);
            if moved >= 0.25 {
                motion += 1;
            }
        }
    }
    let denom = measured as f32;
    SigDelta {
        measured,
        masked,
        sig_any: any as f32 / denom,
        sig25: at25 as f32 / denom,
        sig100: at100 as f32 / denom,
        motion25: motion as f32 / denom,
        baseline: false,
    }
}

fn heat_log_line(engine_frame: u64, cols: u32, rows: u32, delta: &SigDelta, bytes: u64) -> String {
    format!(
        "[heat] frame={engine_frame} cols={cols} rows={rows} measured={} masked={} sig_any={:.4} sig25={:.4} sig100={:.4} motion25={:.4} bytes={bytes} baseline={}",
        delta.measured,
        delta.masked,
        delta.sig_any,
        delta.sig25,
        delta.sig100,
        delta.motion25,
        if delta.baseline { 1 } else { 0 },
    )
}

/// The grid `collect` just read. `cells.len()` is `cols * rows`.
pub(crate) struct CellField {
    pub(crate) engine_frame: u64,
    pub(crate) sampled_ns: u64,
    pub(crate) cols: u32,
    pub(crate) rows: u32,
    pub(crate) cell_px: u32,
    pub(crate) screen_w: u32,
    pub(crate) screen_h: u32,
    pub(crate) cells: Vec<CellSample>,
}

struct Published {
    prev: Option<Arc<CellField>>,
    curr: Arc<CellField>,
    terms: Option<Arc<Vec<PictureTerm>>>,
}

struct Held {
    published: Option<Published>,
    /// Consecutive still fields of one picture key. A clear drops the map.
    runs: HashMap<u64, u32>,
}

/// Newest field wins. `load` and `pair` clone the `Arc`s and drop the guard
/// before the caller reads `cells`. Storing a field keeps the one it replaced,
/// so a reader can diff the pair. `None` drops both, and the picture runs.
pub(crate) struct CellFieldSlot {
    inner: Mutex<Held>,
}

impl CellFieldSlot {
    pub(crate) fn new() -> Self {
        Self { inner: Mutex::new(Held { published: None, runs: HashMap::new() }) }
    }

    pub(crate) fn store(&self, next: Option<Arc<CellField>>) {
        self.store_terms(next, None);
    }

    fn store_terms(&self, next: Option<Arc<CellField>>, terms: Option<Arc<Vec<PictureTerm>>>) {
        let mut guard = self.inner.lock().expect("cell field poisoned");
        match next {
            None => {
                guard.published = None;
                guard.runs.clear();
            }
            Some(curr) => {
                let prev = guard.published.as_ref().map(|published| Arc::clone(&published.curr));
                guard.published = Some(Published { prev, curr, terms });
            }
        }
    }

    fn load(&self) -> Option<Arc<CellField>> {
        self.inner.lock().expect("cell field poisoned").published.as_ref().map(|published| Arc::clone(&published.curr))
    }

    /// `(prev, curr)`. `prev` is `None` after a clear or the first grid of a shape.
    pub(crate) fn pair(&self) -> Option<(Option<Arc<CellField>>, Arc<CellField>)> {
        let guard = self.inner.lock().expect("cell field poisoned");
        let published = guard.published.as_ref()?;
        Some((published.prev.clone(), Arc::clone(&published.curr)))
    }

    /// The field pair and its terms. The guard is dropped before the caller walks them.
    fn picture_view(&self) -> Option<(Option<Arc<CellField>>, Arc<CellField>, Arc<Vec<PictureTerm>>)> {
        let guard = self.inner.lock().expect("cell field poisoned");
        let published = guard.published.as_ref()?;
        let terms = published.terms.clone()?;
        if terms.len() != published.curr.cells.len() {
            return None;
        }
        Some((published.prev.clone(), Arc::clone(&published.curr), terms))
    }

    /// Count a still field of `key`. A field that is not still drops that key.
    fn advance_runs(&self, steps: &[(u64, bool)]) -> u32 {
        let mut guard = self.inner.lock().expect("cell field poisoned");
        let mut next = HashMap::with_capacity(steps.len());
        let mut stable = 0u32;
        for &(key, still) in steps {
            if !still || next.contains_key(&key) {
                continue;
            }
            let n = guard.runs.get(&key).copied().unwrap_or(0).saturating_add(1);
            next.insert(key, n);
            if n >= STILL_FRAMES {
                stable += 1;
            }
        }
        guard.runs = next;
        stable
    }

    fn stored_run(&self, key: u64) -> u32 {
        self.inner.lock().expect("cell field poisoned").runs.get(&key).copied().unwrap_or(0)
    }
}

struct GridSample {
    engine_frame: u64,
    sampled_ns: u64,
    cols: u32,
    rows: u32,
    cell_px: u32,
    screen_w: u32,
    screen_h: u32,
    cells: Vec<CellSample>,
    terms: Vec<PictureTerm>,
}

/// The slot, plus the shape of the last grid that was read. A new `cols`/`rows`
/// publishes `None` for that grid. The next grid of the new shape publishes the field.
struct FieldMemory {
    slot: Arc<CellFieldSlot>,
    seen: bool,
    cols: u32,
    rows: u32,
}

impl FieldMemory {
    fn new() -> Self {
        Self { slot: Arc::new(CellFieldSlot::new()), seen: false, cols: 0, rows: 0 }
    }

    fn share(&self) -> Arc<CellFieldSlot> {
        Arc::clone(&self.slot)
    }

    fn load(&self) -> Option<Arc<CellField>> {
        self.slot.load()
    }

    fn invalidate(&self) {
        self.slot.store(None);
    }

    /// Diff against the field about to be replaced. A shape change stores `None`
    /// and reports a baseline, because that pair is not two published fields.
    fn observe(&mut self, grid: GridSample) -> SigDelta {
        let changed = self.seen && (self.cols != grid.cols || self.rows != grid.rows);
        let prev = if changed { None } else { self.slot.load() };
        let delta = {
            let prev_cells = prev.as_ref().map(|field| field.cells.as_slice()).unwrap_or(&[]);
            sig_delta(prev_cells, &grid.cells, grid.cols, grid.rows)
        };
        let n = (grid.cols as usize).saturating_mul(grid.rows as usize);
        let fit = grid.cells.len() == n && grid.terms.len() == n;
        if changed || !fit {
            self.slot.store(None);
        } else {
            self.slot.store_terms(
                Some(Arc::new(CellField {
                    engine_frame: grid.engine_frame,
                    sampled_ns: grid.sampled_ns,
                    cols: grid.cols,
                    rows: grid.rows,
                    cell_px: grid.cell_px,
                    screen_w: grid.screen_w,
                    screen_h: grid.screen_h,
                    cells: grid.cells,
                })),
                Some(Arc::new(grid.terms)),
            );
        }
        self.seen = true;
        self.cols = grid.cols;
        self.rows = grid.rows;
        delta
    }

    /// One picture line for the field just published. Off does not look at it.
    fn note_pictures(&self, enabled: bool, discs: &[((i32, i32), i32)]) -> Option<String> {
        if !enabled {
            return None;
        }
        let (prev, curr, terms) = self.slot.picture_view()?;
        let proposal = picture_regions(&terms, &curr, discs);
        let mut steps = Vec::with_capacity(proposal.regions.len());
        for region in &proposal.regions {
            let key = picture_key(&region.ids, &curr.cells);
            let still = region_still(prev.as_deref(), &curr, &region.ids);
            steps.push((key, still));
        }
        let stable = self.slot.advance_runs(&steps);
        let bytes = u64::from(curr.cols) * u64::from(curr.rows) * 16;
        Some(pictures_log_line(
            curr.engine_frame,
            proposal.seeds,
            proposal.regions.len(),
            stable,
            proposal.capped,
            bytes,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DirtyMap {
    Clean,
    Regions(Vec<PixelRect>),
    Full,
    Unknown,
}

/// `structure` at or above this is a dirty cell. Same cut as `sig25`.
pub(crate) const SIG_DIRTY: f32 = 0.25;
/// A dirty signature is a local move when its match is at most this many cells away.
pub(crate) const MOVE_RADIUS: u32 = 2;
/// Dilated cells at or above this share of the measured cells are `Full`.
const FULL_FRACTION: f32 = 0.40;
/// More rectangles than this are `Full`.
const MAX_RECTS: usize = 6;

/// Turn the field `curr` replaced into rectangles. `prev == None` is `Unknown`.
/// Disc centers are not seeds. Dilation may still cover those cells.
///
/// One cell of dilation, 8-connected. Neighborhoods merge when they overlap,
/// which is a gap of one cell. A two-cell gap only shares an edge, and that
/// stays two rectangles.
fn regions_since(prev: Option<&CellField>, curr: &CellField, discs: &[((i32, i32), i32)]) -> DirtyMap {
    region_read(prev, curr, discs).map
}

pub(crate) struct RegionRead {
    pub map: DirtyMap,
    /// Dilated cells over measured cells, once that ratio exists.
    pub fraction: Option<f32>,
}

pub(crate) fn region_read(prev: Option<&CellField>, curr: &CellField, discs: &[((i32, i32), i32)]) -> RegionRead {
    let Some(prev) = prev else {
        return RegionRead { map: DirtyMap::Unknown, fraction: None };
    };
    let cols = curr.cols;
    let rows = curr.rows;
    let n = (cols as usize).saturating_mul(rows as usize);
    if cols == 0
        || rows == 0
        || curr.cells.len() != n
        || prev.cols != cols
        || prev.rows != rows
        || prev.cells.len() != n
    {
        return RegionRead { map: DirtyMap::Unknown, fraction: None };
    }
    let mut measured = 0u32;
    for cell in &curr.cells {
        if cell.luma >= 0.0 {
            measured += 1;
        }
    }
    if measured == 0 {
        return RegionRead { map: DirtyMap::Unknown, fraction: None };
    }

    let px = curr.cell_px.max(1) as f32;
    let mut seed = vec![false; n];
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            let Some(structure) = cell_structure(&prev.cells[i], &curr.cells[i]) else {
                continue;
            };
            if structure < SIG_DIRTY {
                continue;
            }
            let cx = (col as f32 + 0.5) * px;
            let cy = (row as f32 + 0.5) * px;
            if discs.iter().any(|&(origin, side)| disc_covers(cx, cy, origin, side)) {
                continue;
            }
            seed[i] = true;
        }
    }
    if !seed.iter().any(|&is| is) {
        return RegionRead { map: DirtyMap::Clean, fraction: Some(0.0) };
    }

    let mut dilated = vec![false; n];
    for row in 0..rows {
        for col in 0..cols {
            if !seed[(row * cols + col) as usize] {
                continue;
            }
            mark_neighborhood(&mut dilated, cols, rows, col, row, 1);
        }
    }
    let dilated_n = dilated.iter().filter(|&&on| on).count() as u32;
    let fraction = Some(dilated_n as f32 / measured as f32);
    if share_reached(dilated_n, measured, FULL_FRACTION) {
        return RegionRead { map: DirtyMap::Full, fraction };
    }

    let mut parent: Vec<usize> = (0..n).collect();
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            if !seed[i] {
                continue;
            }
            let r0 = row.saturating_sub(2);
            let r1 = (row + 2).min(rows - 1);
            let c0 = col.saturating_sub(2);
            let c1 = (col + 2).min(cols - 1);
            for rr in r0..=r1 {
                for cc in c0..=c1 {
                    let j = (rr * cols + cc) as usize;
                    if seed[j] {
                        unite(&mut parent, i, j);
                    }
                }
            }
        }
    }

    let mut bounds: Vec<Option<(u32, u32, u32, u32)>> = vec![None; n];
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            if !seed[i] {
                continue;
            }
            let root = find_root(&mut parent, i);
            let c0 = col.saturating_sub(1);
            let c1 = (col + 1).min(cols - 1);
            let r0 = row.saturating_sub(1);
            let r1 = (row + 1).min(rows - 1);
            bounds[root] = Some(match bounds[root] {
                None => (c0, r0, c1, r1),
                Some((bc0, br0, bc1, br1)) => (bc0.min(c0), br0.min(r0), bc1.max(c1), br1.max(r1)),
            });
        }
    }

    let cell_px = curr.cell_px.max(1);
    let mut rects = Vec::new();
    for bound in bounds.into_iter().flatten() {
        let rect = pixel_rect(bound.0, bound.1, bound.2, bound.3, cell_px, curr.screen_w, curr.screen_h);
        if rect.w > 0 && rect.h > 0 {
            rects.push(rect);
        }
    }
    rects.sort_by(|a, b| a.y.cmp(&b.y).then(a.x.cmp(&b.x)));
    merge_overlapping(&mut rects);
    if rects.len() > MAX_RECTS {
        return RegionRead { map: DirtyMap::Full, fraction };
    }
    if rects.iter().any(|rect| rect_share_reached(rect, curr.screen_w, curr.screen_h)) {
        return RegionRead { map: DirtyMap::Full, fraction };
    }
    RegionRead { map: DirtyMap::Regions(rects), fraction }
}

/// A dirty cell is explained when its signature matches a different dirty cell's previous signature within `MOVE_RADIUS`.
pub(crate) fn reordered_field(prev: &CellField, curr: &CellField, discs: &[((i32, i32), i32)]) -> bool {
    let cols = curr.cols;
    let rows = curr.rows;
    let n = (cols as usize).saturating_mul(rows as usize);
    if cols == 0
        || rows == 0
        || curr.cells.len() != n
        || prev.cols != cols
        || prev.rows != rows
        || prev.cells.len() != n
    {
        return false;
    }
    let px = curr.cell_px.max(1) as f32;
    let mut seeds = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            let Some(structure) = cell_structure(&prev.cells[i], &curr.cells[i]) else {
                continue;
            };
            if structure < SIG_DIRTY {
                continue;
            }
            let cx = (col as f32 + 0.5) * px;
            let cy = (row as f32 + 0.5) * px;
            if discs.iter().any(|&(origin, side)| disc_covers(cx, cy, origin, side)) {
                continue;
            }
            seeds.push(i);
        }
    }
    if seeds.is_empty() {
        return false;
    }
    let mut slot_of = vec![None; n];
    for (slot, &cell) in seeds.iter().enumerate() {
        slot_of[cell] = Some(slot);
    }
    let mut adj = vec![Vec::new(); seeds.len()];
    for (slot, &i) in seeds.iter().enumerate() {
        let col = (i as u32) % cols;
        let row = (i as u32) / cols;
        let r0 = row.saturating_sub(MOVE_RADIUS);
        let r1 = (row + MOVE_RADIUS).min(rows - 1);
        let c0 = col.saturating_sub(MOVE_RADIUS);
        let c1 = (col + MOVE_RADIUS).min(cols - 1);
        for rr in r0..=r1 {
            for cc in c0..=c1 {
                let j = (rr * cols + cc) as usize;
                if j == i {
                    continue;
                }
                let Some(donor) = slot_of[j] else {
                    continue;
                };
                let previous = &prev.cells[j];
                if previous.luma < 0.0 || previous.cb <= 5.0 {
                    continue;
                }
                if (curr.cells[i].cb - previous.cb).abs() * 12.0 < SIG_DIRTY {
                    adj[slot].push(donor);
                }
            }
        }
    }
    assignment_covers(&adj)
}

/// True when every claimant has its own donor. One donor does not explain two cells.
fn assignment_covers(adj: &[Vec<usize>]) -> bool {
    let n = adj.len();
    if n == 0 {
        return false;
    }
    let mut pair = vec![usize::MAX; n];
    let mut seen = vec![0u32; n];
    let mut stamp = 0u32;
    for claimant in 0..n {
        stamp += 1;
        if !assign_donor(claimant, adj, &mut pair, &mut seen, stamp) {
            return false;
        }
    }
    true
}

fn assign_donor(claimant: usize, adj: &[Vec<usize>], pair: &mut [usize], seen: &mut [u32], stamp: u32) -> bool {
    for &donor in &adj[claimant] {
        if seen[donor] == stamp {
            continue;
        }
        seen[donor] = stamp;
        if pair[donor] == usize::MAX || assign_donor(pair[donor], adj, pair, seen, stamp) {
            pair[donor] = claimant;
            return true;
        }
    }
    false
}

fn cell_structure(before: &CellSample, cell: &CellSample) -> Option<f32> {
    if cell.luma < 0.0 || before.cb <= 5.0 || cell.cb <= 5.0 {
        return None;
    }
    Some(((cell.cb - before.cb).abs() * 12.0).min(1.0))
}

fn mark_neighborhood(grid: &mut [bool], cols: u32, rows: u32, col: u32, row: u32, radius: u32) {
    let r0 = row.saturating_sub(radius);
    let r1 = (row + radius).min(rows - 1);
    let c0 = col.saturating_sub(radius);
    let c1 = (col + radius).min(cols - 1);
    for rr in r0..=r1 {
        for cc in c0..=c1 {
            grid[(rr * cols + cc) as usize] = true;
        }
    }
}

fn find_root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn unite(parent: &mut [usize], a: usize, b: usize) {
    let ra = find_root(parent, a);
    let rb = find_root(parent, b);
    if ra != rb {
        parent[rb] = ra;
    }
}

fn pixel_rect(c0: u32, r0: u32, c1: u32, r1: u32, cell_px: u32, screen_w: u32, screen_h: u32) -> PixelRect {
    let x0 = c0.saturating_mul(cell_px).min(screen_w);
    let x1 = c1.saturating_add(1).saturating_mul(cell_px).min(screen_w);
    let y0 = r0.saturating_mul(cell_px).min(screen_h);
    let y1 = r1.saturating_add(1).saturating_mul(cell_px).min(screen_h);
    PixelRect {
        x: x0 as i32,
        y: y0 as i32,
        w: x1.saturating_sub(x0) as i32,
        h: y1.saturating_sub(y0) as i32,
    }
}

fn share_reached(part: u32, whole: u32, fraction: f32) -> bool {
    if whole == 0 {
        return false;
    }
    let ticks = 10_000u128;
    let need = (fraction as f64 * ticks as f64).round() as u128;
    (part as u128) * ticks >= (whole as u128) * need
}

fn rect_share_reached(rect: &PixelRect, screen_w: u32, screen_h: u32) -> bool {
    let area = (rect.w as u128).saturating_mul(rect.h as u128);
    let screen = (screen_w as u128).saturating_mul(screen_h as u128);
    if screen == 0 {
        return false;
    }
    let ticks = 10_000u128;
    let need = (FULL_FRACTION as f64 * ticks as f64).round() as u128;
    area * ticks >= screen * need
}

fn overlaps(a: PixelRect, b: PixelRect) -> bool {
    let ax1 = a.x.saturating_add(a.w);
    let ay1 = a.y.saturating_add(a.h);
    let bx1 = b.x.saturating_add(b.w);
    let by1 = b.y.saturating_add(b.h);
    a.x < bx1 && b.x < ax1 && a.y < by1 && b.y < ay1
}

fn union_rect(a: PixelRect, b: PixelRect) -> PixelRect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.x.saturating_add(a.w).max(b.x.saturating_add(b.w));
    let y1 = a.y.saturating_add(a.h).max(b.y.saturating_add(b.h));
    PixelRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

fn merge_overlapping(rects: &mut Vec<PixelRect>) {
    loop {
        let mut merged = false;
        let mut i = 0;
        while i < rects.len() {
            let mut j = i + 1;
            while j < rects.len() {
                if overlaps(rects[i], rects[j]) {
                    rects[i] = union_rect(rects[i], rects[j]);
                    rects.swap_remove(j);
                    merged = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !merged {
            break;
        }
    }
    rects.sort_by(|a, b| a.y.cmp(&b.y).then(a.x.cmp(&b.x)));
}

/// Nearest rank on a copy. Index for fraction `p` is `floor(p * (n - 1))`.
pub(crate) fn present_line(samples_ms: &[f32]) -> String {
    let n = samples_ms.len();
    if n == 0 {
        return "[present] n=0 p50_ms=0.0 p99_ms=0.0".to_string();
    }
    let mut sorted = samples_ms.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p50 = sorted[rank_index(n, 0.50)];
    let p99 = sorted[rank_index(n, 0.99)];
    format!("[present] n={n} p50_ms={p50:.1} p99_ms={p99:.1}")
}

fn rank_index(n: usize, p: f64) -> usize {
    let index = (p * (n - 1) as f64).floor() as usize;
    index.min(n - 1)
}

/// Distance from a point to a rect. 0 when the point is inside. A width of
/// 1 or less is no rect, matching the shader.
fn rect_outset(px: f32, py: f32, r: [f32; 4]) -> f32 {
    let (x, y, w, h) = (r[0], r[1], r[2], r[3]);
    if w <= 1.0 || h <= 0.0 {
        return f32::MAX;
    }
    let dx = if px < x {
        x - px
    } else if px >= x + w {
        px - (x + w)
    } else {
        0.0
    };
    let dy = if py < y {
        y - py
    } else if py >= y + h {
        py - (y + h)
    } else {
        0.0
    };
    if dx == 0.0 && dy == 0.0 {
        0.0
    } else {
        (dx * dx + dy * dy).sqrt()
    }
}

fn disc_covers(px: f32, py: f32, origin: (i32, i32), side: i32) -> bool {
    side > 1
        && px >= origin.0 as f32
        && py >= origin.1 as f32
        && px < origin.0 as f32 + side as f32
        && py < origin.1 as f32 + side as f32
}

/// One cell of the terms buffer. `pad` is stored by the shader and not read.
#[derive(Clone, Copy)]
struct PictureTerm {
    text: f32,
    color: f32,
    edge: f32,
}

/// Top of the shader's "no text" smoothstep. A cell at this value is not a seed.
const TEXT_MAX: f32 = 0.20;
const COLOR_MIN: f32 = 0.25;
const EDGE_MIN: f32 = 0.50;

fn pictures_choice(value: Option<&str>) -> bool {
    value == Some("1")
}

/// A measured cell with low text and either chroma or edge. A disc center is
/// excluded by `picture_regions`, not here. Highlight cells are seeds only
/// when the early-out left them non-zero, which it does not.
fn picture_seed(cell: &CellSample, term: &PictureTerm) -> bool {
    cell.luma >= 0.0 && term.text < TEXT_MAX && (term.color >= COLOR_MIN || term.edge >= EDGE_MIN)
}

const MIN_W: i32 = 160;
const MIN_H: i32 = 120;
/// Seed cells in the box, over every cell in the box. A window frame falls under this.
const FILL: f32 = 0.60;
const MAX_PICTURES: usize = 4;

struct PictureRegion {
    rect: PixelRect,
    ids: Vec<u32>,
}

struct PictureProposal {
    seeds: u32,
    capped: bool,
    regions: Vec<PictureRegion>,
}

/// 4-connected seed blocks, with no dilation. Overlap and a shared edge merge.
/// This is not `regions_since`: there is no `Full`.
fn picture_regions(terms: &[PictureTerm], field: &CellField, discs: &[((i32, i32), i32)]) -> PictureProposal {
    let cols = field.cols;
    let rows = field.rows;
    let n = (cols as usize).saturating_mul(rows as usize);
    if cols == 0 || rows == 0 || field.cells.len() != n || terms.len() != n {
        return PictureProposal { seeds: 0, capped: false, regions: Vec::new() };
    }
    let px = field.cell_px.max(1) as f32;
    let mut seed = vec![false; n];
    let mut seeds = 0u32;
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            if !picture_seed(&field.cells[i], &terms[i]) {
                continue;
            }
            let cx = (col as f32 + 0.5) * px;
            let cy = (row as f32 + 0.5) * px;
            if discs.iter().any(|&(origin, side)| disc_covers(cx, cy, origin, side)) {
                continue;
            }
            seed[i] = true;
            seeds += 1;
        }
    }
    if seeds == 0 {
        return PictureProposal { seeds, capped: false, regions: Vec::new() };
    }

    let mut parent: Vec<usize> = (0..n).collect();
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            if !seed[i] {
                continue;
            }
            if col + 1 < cols && seed[i + 1] {
                unite(&mut parent, i, i + 1);
            }
            if row + 1 < rows {
                let below = i + cols as usize;
                if seed[below] {
                    unite(&mut parent, i, below);
                }
            }
        }
    }

    let mut groups: HashMap<usize, (u32, u32, u32, u32, Vec<u32>)> = HashMap::new();
    for row in 0..rows {
        for col in 0..cols {
            let i = (row * cols + col) as usize;
            if !seed[i] {
                continue;
            }
            let root = find_root(&mut parent, i);
            let entry = groups.entry(root).or_insert((col, row, col, row, Vec::new()));
            entry.0 = entry.0.min(col);
            entry.1 = entry.1.min(row);
            entry.2 = entry.2.max(col);
            entry.3 = entry.3.max(row);
            entry.4.push(i as u32);
        }
    }

    let cell_px = field.cell_px.max(1);
    let mut regions = Vec::new();
    for (_, (c0, r0, c1, r1, ids)) in groups {
        let box_cells = (c1 - c0 + 1) * (r1 - r0 + 1);
        if !fill_reached(ids.len() as u32, box_cells) {
            continue;
        }
        let rect = pixel_rect(c0, r0, c1, r1, cell_px, field.screen_w, field.screen_h);
        if rect.w < MIN_W || rect.h < MIN_H {
            continue;
        }
        regions.push(PictureRegion { rect, ids });
    }
    merge_picture_regions(&mut regions);
    regions.sort_by(|a, b| a.rect.y.cmp(&b.rect.y).then(a.rect.x.cmp(&b.rect.x)));
    let capped = regions.len() > MAX_PICTURES;
    if capped {
        regions.sort_by(|a, b| {
            let area = |region: &PictureRegion| i64::from(region.rect.w) * i64::from(region.rect.h);
            area(b).cmp(&area(a)).then(a.rect.y.cmp(&b.rect.y)).then(a.rect.x.cmp(&b.rect.x))
        });
        regions.truncate(MAX_PICTURES);
        regions.sort_by(|a, b| a.rect.y.cmp(&b.rect.y).then(a.rect.x.cmp(&b.rect.x)));
    }
    PictureProposal { seeds, capped, regions }
}

fn fill_reached(seeds: u32, cells: u32) -> bool {
    if cells == 0 {
        return false;
    }
    let ticks = 10_000u128;
    let need = (FILL as f64 * ticks as f64).round() as u128;
    (seeds as u128) * ticks >= (cells as u128) * need
}

/// Positive-area overlap, or a shared edge of positive length. A corner does not join.
fn picture_joins(a: PixelRect, b: PixelRect) -> bool {
    let ax1 = a.x.saturating_add(a.w);
    let ay1 = a.y.saturating_add(a.h);
    let bx1 = b.x.saturating_add(b.w);
    let by1 = b.y.saturating_add(b.h);
    let x_overlap = a.x < bx1 && b.x < ax1;
    let y_overlap = a.y < by1 && b.y < ay1;
    let x_touch = ax1 == b.x || bx1 == a.x;
    let y_touch = ay1 == b.y || by1 == a.y;
    (x_overlap && y_overlap) || (x_touch && y_overlap) || (y_touch && x_overlap)
}

fn merge_picture_regions(regions: &mut Vec<PictureRegion>) {
    loop {
        let mut merged = false;
        let mut i = 0;
        while i < regions.len() {
            let mut j = i + 1;
            while j < regions.len() {
                if picture_joins(regions[i].rect, regions[j].rect) {
                    let other = regions.swap_remove(j);
                    regions[i].rect = union_rect(regions[i].rect, other.rect);
                    regions[i].ids.extend(other.ids);
                    merged = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !merged {
            break;
        }
    }
}

/// Five published fields of one key, each of them still.
const STILL_FRAMES: u32 = 5;
const MOTION_STILL: f32 = 0.25;

fn picture_key(ids: &[u32], cells: &[CellSample]) -> u64 {
    let mut order = ids.to_vec();
    order.sort_unstable();
    order.dedup();
    let mut hash = 0xcbf29ce484222325u64;
    for id in order {
        hash ^= u64::from(id);
        hash = hash.wrapping_mul(0x100000001b3);
        let bits = cells.get(id as usize).map(|cell| cell.cb.to_bits()).unwrap_or(0);
        hash ^= u64::from(bits);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn cell_motion(before: &CellSample, cell: &CellSample) -> Option<f32> {
    if before.luma < 0.0 || cell.luma < 0.0 {
        return None;
    }
    Some((((cell.luma - before.luma).abs() + (cell.cr - before.cr).abs()) * 1.5).min(1.0))
}

fn seed_still(before: &CellSample, cell: &CellSample) -> bool {
    let Some(structure) = cell_structure(before, cell) else {
        return false;
    };
    if structure != 0.0 {
        return false;
    }
    cell_motion(before, cell).is_some_and(|motion| motion < MOTION_STILL)
}

fn region_still(prev: Option<&CellField>, curr: &CellField, ids: &[u32]) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    if prev.cols != curr.cols || prev.rows != curr.rows || prev.cells.len() != curr.cells.len() {
        return false;
    }
    ids.iter().all(|&id| {
        let Some(before) = prev.cells.get(id as usize) else {
            return false;
        };
        let Some(cell) = curr.cells.get(id as usize) else {
            return false;
        };
        seed_still(before, cell)
    })
}

fn pictures_log_line(frame: u64, seeds: u32, regions: usize, stable: u32, capped: bool, bytes: u64) -> String {
    format!(
        "[pictures] frame={frame} seeds={seeds} regions={regions} stable={stable} capped={} bytes={bytes}",
        if capped { 1 } else { 0 },
    )
}

/// While a mark is showing: interior becomes `W_MARK_HOT` and the 12 px
/// margin gains text weight. Nothing past that margin changes. Cells under
/// a disc stay as the shader left them. No live rect leaves the grid alone,
/// which is the revert when the mark has stopped showing.
fn stamp_visible_marks(
    heat: &mut [f32],
    cols: u32,
    rows: u32,
    cell_px: u32,
    marks: &[[f32; 4]; 3],
    discs: &[((i32, i32), i32)],
) {
    if cols == 0 || rows == 0 {
        return;
    }
    let n = (cols as usize).saturating_mul(rows as usize);
    if heat.len() != n {
        return;
    }
    let live = marks.iter().any(|r| r[2] > 1.0 && r[3] > 0.0);
    if !live {
        return;
    }
    let cell = cell_px.max(1) as f32;
    for row in 0..rows {
        for col in 0..cols {
            let cx = (col as f32 + 0.5) * cell;
            let cy = (row as f32 + 0.5) * cell;
            if discs.iter().any(|&(origin, side)| disc_covers(cx, cy, origin, side)) {
                continue;
            }
            let mut inside = false;
            let mut margin = false;
            for r in marks {
                let d = rect_outset(cx, cy, *r);
                if d <= 0.0 {
                    inside = true;
                    break;
                } else if d <= MARK_MARGIN_PX {
                    margin = true;
                }
            }
            let i = (row * cols + col) as usize;
            if inside {
                heat[i] = W_MARK_HOT;
            } else if margin {
                heat[i] += W_TEXT;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn grid(fill: f32) -> Vec<f32> {
        vec![fill; 4 * 4]
    }

    #[test]
    fn a_showing_mark_is_one_text_weight_and_the_frame_stays() {
        let mut heat = grid(0.5);
        let mut marks = [[0.0; 4]; 3];
        // Cells are 40 px, centers at 20, 60, 100, 140.
        // The rect covers (20, 20) only. (60, 20) is 30 px outside, past
        // the 12 px margin. That cell used to cool. It stays at the picture.
        marks[0] = [0.0, 0.0, 30.0, 30.0];
        stamp_visible_marks(&mut heat, 4, 4, 40, &marks, &[]);
        let at = |c, r| heat[(r * 4 + c) as usize];
        assert_eq!(W_MARK_HOT, 1.0);
        assert_eq!(at(0, 0), 1.0);
        assert!((at(1, 0) - 0.5).abs() < 1e-5, "frame {}", at(1, 0));
        assert!((at(2, 0) - 0.5).abs() < 1e-5, "untouched {}", at(2, 0));
    }

    #[test]
    fn the_margin_adds_text_weight_and_a_gone_mark_adds_nothing() {
        let mut heat = grid(0.2);
        let mut marks = [[0.0; 4]; 3];
        // Center (60, 60) is 4 px outside a rect that ends at x=56.
        marks[0] = [0.0, 48.0, 56.0, 24.0];
        stamp_visible_marks(&mut heat, 4, 4, 40, &marks, &[]);
        let margin = heat[1 * 4 + 1];
        assert!((margin - (0.2 + W_TEXT)).abs() < 1e-5, "margin {margin}");
        let mut cleared = grid(0.2);
        stamp_visible_marks(&mut cleared, 4, 4, 40, &[[0.0; 4]; 3], &[]);
        assert!(cleared.iter().all(|h| (*h - 0.2).abs() < 1e-5));
    }

    #[test]
    fn the_disc_is_not_stamped() {
        let mut heat = grid(0.0);
        let mut marks = [[0.0; 4]; 3];
        marks[0] = [0.0, 0.0, 200.0, 200.0];
        stamp_visible_marks(&mut heat, 4, 4, 40, &marks, &[((0, 0), 80)]);
        assert_eq!(heat[0], 0.0);
        assert_eq!(heat[2 * 4 + 2], W_MARK_HOT);
    }

    fn cell(luma: f32, cb: f32, cr: f32) -> CellSample {
        CellSample { luma, cb, cr }
    }

    #[test]
    fn hp0_sig_delta_on_a_two_cell_pair() {
        let step = 0.25f32 / 12.0;
        let prev = [cell(0.4, 6.0, 0.0), cell(-1.0, 0.0, 0.0)];
        let curr = [cell(0.4, 6.0 + step, 0.0), cell(-1.0, 0.0, 0.0)];
        let quarter = sig_delta(&prev, &curr, 2, 1);
        assert!(!quarter.baseline);
        assert_eq!(quarter.measured, 1);
        assert_eq!(quarter.masked, 1);
        assert!((quarter.sig_any - 1.0).abs() < 1e-5, "sig_any {}", quarter.sig_any);
        assert!((quarter.sig25 - 1.0).abs() < 1e-5, "sig25 {}", quarter.sig25);
        assert_eq!(quarter.sig100, 0.0);
        assert_eq!(quarter.motion25, 0.0);

        let full = 1.0f32 / 12.0;
        let prev_full = [cell(0.4, 6.0, 0.0), cell(0.4, 6.0, 0.0)];
        let curr_full = [cell(0.4, 6.0 + full, 0.0), cell(0.4, 6.0, 0.0)];
        let hundred = sig_delta(&prev_full, &curr_full, 2, 1);
        assert_eq!(hundred.measured, 2);
        assert_eq!(hundred.masked, 0);
        assert!((hundred.sig100 - 0.5).abs() < 1e-5, "sig100 {}", hundred.sig100);
        assert!((hundred.sig25 - 0.5).abs() < 1e-5, "sig25 {}", hundred.sig25);

        let baseline = sig_delta(&[], &curr_full, 2, 1);
        assert!(baseline.baseline);
        assert_eq!(baseline.measured, 2);
        assert_eq!(baseline.sig_any, 0.0);
        assert_eq!(baseline.sig25, 0.0);
        assert_eq!(baseline.sig100, 0.0);
        assert_eq!(baseline.motion25, 0.0);

        let dark = [cell(-1.0, 0.0, 0.0), cell(-1.0, 0.0, 0.0)];
        let none = sig_delta(&dark, &dark, 2, 1);
        assert!(!none.baseline);
        assert_eq!(none.measured, 0);
        assert_eq!(none.masked, 2);
        assert_eq!(none.sig25, 0.0);
        assert_eq!(none.sig_any, 0.0);
        assert_eq!(none.motion25, 0.0);

        let moved = [cell(1.4, 6.0, 0.0), cell(-1.0, 0.0, 0.0)];
        let motion = sig_delta(&prev, &moved, 2, 1);
        assert!((motion.motion25 - 1.0).abs() < 1e-5, "motion25 {}", motion.motion25);
        assert_eq!(motion.sig_any, 0.0);

        let shorter = [cell(0.4, 6.0, 0.0)];
        let resized = sig_delta(&shorter, &curr_full, 2, 1);
        assert!(resized.baseline);
        assert_eq!(resized.measured, 2);
        assert_eq!(resized.sig25, 0.0);
    }

    #[test]
    fn hp0_heat_and_present_lines() {
        let delta = SigDelta {
            measured: 1296,
            masked: 0,
            sig_any: 0.5,
            sig25: 0.25,
            sig100: 1.0,
            motion25: 0.0,
            baseline: false,
        };
        assert_eq!(
            heat_log_line(9, 48, 27, &delta, 20736),
            "[heat] frame=9 cols=48 rows=27 measured=1296 masked=0 sig_any=0.5000 sig25=0.2500 sig100=1.0000 motion25=0.0000 bytes=20736 baseline=0",
        );
        let first = SigDelta { baseline: true, sig_any: 0.0, sig25: 0.0, sig100: 0.0, motion25: 0.0, ..delta };
        assert!(heat_log_line(1, 48, 27, &first, 20736).ends_with("baseline=1"));

        assert_eq!(present_line(&[]), "[present] n=0 p50_ms=0.0 p99_ms=0.0");
        assert_eq!(present_line(&[4.0]), "[present] n=1 p50_ms=4.0 p99_ms=4.0");
        let samples: Vec<f32> = (0..64).rev().map(|i| i as f32).collect();
        assert_eq!(present_line(&samples), "[present] n=64 p50_ms=31.0 p99_ms=62.0");
    }

    fn grid_of(cols: u32, rows: u32, frame: u64, ns: u64, sample: CellSample) -> GridSample {
        let n = (cols * rows) as usize;
        GridSample {
            engine_frame: frame,
            sampled_ns: ns,
            cols,
            rows,
            cell_px: 40,
            screen_w: cols * 40,
            screen_h: rows * 40,
            cells: vec![sample; n],
            terms: vec![PictureTerm { text: 0.0, color: 0.0, edge: 0.0 }; n],
        }
    }

    #[test]
    fn hp1_reader_drops_the_mutex_before_the_cells() {
        let slot = CellFieldSlot::new();
        let field = Arc::new(CellField {
            engine_frame: 4,
            sampled_ns: 50,
            cols: 1,
            rows: 1,
            cell_px: 40,
            screen_w: 40,
            screen_h: 40,
            cells: vec![cell(0.2, 6.0, 0.0)],
        });
        slot.store(Some(Arc::clone(&field)));
        let got = slot.load().expect("stored field");
        // `Mutex` is not reentrant. A guard still held from `load` deadlocks here.
        slot.store(None);
        assert!(slot.load().is_none());
        assert_eq!(got.engine_frame, 4);
        assert_eq!(got.sampled_ns, 50);
        assert_eq!(got.cells.len(), 1);
        assert_eq!(got.cells[0].luma, 0.2);
        assert_eq!(got.cells[0].cb, 6.0);
    }

    #[test]
    fn hp1_shape_change_publishes_none_then_the_next_field() {
        let mut mem = FieldMemory::new();
        let step = 0.25f32 / 12.0;
        let first = mem.observe(grid_of(2, 2, 1, 10, cell(0.4, 6.0, 0.0)));
        assert!(first.baseline);
        assert_eq!(first.measured, 4);
        let opened = mem.load().expect("first grid");
        assert_eq!(opened.cols, 2);
        assert_eq!(opened.rows, 2);
        assert_eq!(opened.engine_frame, 1);
        assert_eq!(opened.sampled_ns, 10);
        assert_eq!(opened.cell_px, 40);
        assert_eq!(opened.screen_w, 80);
        assert_eq!(opened.screen_h, 80);
        assert_eq!(opened.cells.len(), 4);

        let second = mem.observe(grid_of(2, 2, 2, 20, cell(0.4, 6.0 + step, 0.0)));
        assert!(!second.baseline);
        assert!((second.sig25 - 1.0).abs() < 1e-5, "sig25 {}", second.sig25);
        assert_eq!(second.sig100, 0.0);
        let replaced = mem.load().expect("second grid");
        assert_eq!(replaced.engine_frame, 2);
        assert_eq!(replaced.cells[0].cb, 6.0 + step);

        // 4×1 has the same cell count as 2×2. Pairing them would not be a baseline.
        let changed = mem.observe(grid_of(4, 1, 3, 30, cell(0.4, 6.0 + step, 0.0)));
        assert!(changed.baseline);
        assert_eq!(changed.measured, 4);
        assert!(mem.load().is_none());

        let next = mem.observe(grid_of(4, 1, 4, 40, cell(0.4, 6.0, 0.0)));
        assert!(next.baseline);
        let field = mem.load().expect("field after the change");
        assert_eq!(field.cols, 4);
        assert_eq!(field.rows, 1);
        assert_eq!(field.engine_frame, 4);
        assert_eq!(field.sampled_ns, 40);
        assert_eq!(field.cells.len(), 4);
        assert_eq!(field.cells[0].cb, 6.0);

        mem.invalidate();
        assert!(mem.load().is_none());
        let after_gap = mem.observe(grid_of(4, 1, 5, 50, cell(0.4, 6.0 + step, 0.0)));
        assert!(after_gap.baseline);
        assert_eq!(mem.load().expect("field after the gap").engine_frame, 5);
    }

    fn dirty_at(cols: u32, rows: u32, screen_w: u32, screen_h: u32, at: &[(u32, u32)]) -> (CellField, CellField) {
        let n = (cols * rows) as usize;
        let mut cells = vec![cell(0.4, 6.0, 0.0); n];
        for &(c, r) in at {
            cells[(r * cols + c) as usize].cb = 6.0 + SIG_DIRTY / 12.0;
        }
        let prev = CellField {
            engine_frame: 1,
            sampled_ns: 1,
            cols,
            rows,
            cell_px: 40,
            screen_w,
            screen_h,
            cells: vec![cell(0.4, 6.0, 0.0); n],
        };
        let curr = CellField {
            engine_frame: 2,
            sampled_ns: 2,
            cols,
            rows,
            cell_px: 40,
            screen_w,
            screen_h,
            cells,
        };
        (prev, curr)
    }

    #[test]
    fn hp2_one_dirty_cell_dilates_to_three_by_three() {
        // 5×5 keeps a 3×3 under the 40% full cut (9/25 of the cells, 36% of the screen).
        let (prev, curr) = dirty_at(5, 5, 200, 200, &[(2, 2)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[]),
            DirtyMap::Regions(vec![PixelRect { x: 40, y: 40, w: 120, h: 120 }]),
        );
        let (prev, curr) = dirty_at(5, 5, 200, 200, &[(0, 0)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[]),
            DirtyMap::Regions(vec![PixelRect { x: 0, y: 0, w: 80, h: 80 }]),
        );
    }

    #[test]
    fn hp2_a_two_cell_gap_stays_two_rectangles() {
        // Cols 0 and 3 have two cells between them. The dilated ranges share an edge.
        let (prev, curr) = dirty_at(8, 5, 320, 200, &[(0, 2), (3, 2)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[]),
            DirtyMap::Regions(vec![
                PixelRect { x: 0, y: 40, w: 80, h: 120 },
                PixelRect { x: 80, y: 40, w: 120, h: 120 },
            ]),
        );
        // Cols 0 and 2 have one cell between them. The neighborhoods overlap.
        let (prev, curr) = dirty_at(8, 5, 320, 200, &[(0, 2), (2, 2)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[]),
            DirtyMap::Regions(vec![PixelRect { x: 0, y: 40, w: 160, h: 120 }]),
        );
        // Diagonal neighbors are one cell apart in 8-connected distance.
        let (prev, curr) = dirty_at(9, 9, 360, 360, &[(1, 1), (3, 3)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[]),
            DirtyMap::Regions(vec![PixelRect { x: 0, y: 0, w: 200, h: 200 }]),
        );
    }

    #[test]
    fn hp2_a_disc_cell_is_not_a_seed() {
        let masked = CellField {
            engine_frame: 1,
            sampled_ns: 1,
            cols: 1,
            rows: 1,
            cell_px: 40,
            screen_w: 40,
            screen_h: 40,
            cells: vec![cell(-1.0, 0.0, 0.0)],
        };
        assert_eq!(regions_since(Some(&masked), &masked, &[((0, 0), 40)]), DirtyMap::Unknown);

        let still = CellField {
            engine_frame: 1,
            sampled_ns: 1,
            cols: 1,
            rows: 1,
            cell_px: 40,
            screen_w: 40,
            screen_h: 40,
            cells: vec![cell(0.4, 6.0, 0.0)],
        };
        assert_eq!(regions_since(Some(&still), &still, &[((0, 0), 40)]), DirtyMap::Clean);

        // The disc cell's signature moved. It is still not a seed.
        let (prev, curr) = dirty_at(6, 5, 240, 200, &[(1, 1)]);
        assert_eq!(regions_since(Some(&prev), &curr, &[((40, 40), 40)]), DirtyMap::Clean);

        // Either disc excludes its center. A neighbor's dilation covers the first disc.
        let (prev, curr) = dirty_at(2, 1, 80, 40, &[(0, 0), (1, 0)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[((0, 0), 40), ((40, 0), 40)]),
            DirtyMap::Clean,
        );
        let (prev, curr) = dirty_at(6, 5, 240, 200, &[(2, 1)]);
        assert_eq!(
            regions_since(Some(&prev), &curr, &[((40, 40), 40)]),
            DirtyMap::Regions(vec![PixelRect { x: 40, y: 0, w: 120, h: 120 }]),
        );
    }

    #[test]
    fn hp2_full_when_the_field_is_wide_or_busy() {
        assert_eq!(SIG_DIRTY, 0.25);
        assert_eq!(FULL_FRACTION, 0.40);
        assert_eq!(MAX_RECTS, 6);

        // 38 seeds at the left of a 100-cell row dilate to 39 cells, under both cuts.
        let under: Vec<(u32, u32)> = (0..38).map(|c| (c, 0)).collect();
        let (prev, curr) = dirty_at(100, 1, 4000, 40, &under);
        assert!(matches!(regions_since(Some(&prev), &curr, &[]), DirtyMap::Regions(ref rects) if rects.len() == 1));

        // 39 seeds dilate to 40 cells, and that run is also 40% of the screen.
        let at: Vec<(u32, u32)> = (0..39).map(|c| (c, 0)).collect();
        let (prev, curr) = dirty_at(100, 1, 4000, 40, &at);
        assert_eq!(regions_since(Some(&prev), &curr, &[]), DirtyMap::Full);

        let six: Vec<(u32, u32)> = (0..6).map(|i| (i * 5, 0)).collect();
        let (prev, curr) = dirty_at(100, 1, 4000, 40, &six);
        match regions_since(Some(&prev), &curr, &[]) {
            DirtyMap::Regions(rects) => {
                assert_eq!(rects.len(), 6);
                assert!(rects.windows(2).all(|pair| pair[0].x < pair[1].x));
            }
            other => panic!("six rectangles stayed regions, got {other:?}"),
        }
        let seven: Vec<(u32, u32)> = (0..7).map(|i| (i * 5, 0)).collect();
        let (prev, curr) = dirty_at(100, 1, 4000, 40, &seven);
        assert_eq!(regions_since(Some(&prev), &curr, &[]), DirtyMap::Full);

        // 4 dilated cells of 25 is under 40%. The 80×80 rect is 64% of a 100×100 screen.
        let (prev, curr) = dirty_at(5, 5, 100, 100, &[(0, 0)]);
        assert_eq!(regions_since(Some(&prev), &curr, &[]), DirtyMap::Full);
    }

    #[test]
    fn hp2_no_field_is_unknown_and_a_small_step_is_clean() {
        let (prev, curr) = dirty_at(5, 5, 200, 200, &[(2, 2)]);
        assert_eq!(regions_since(None, &curr, &[]), DirtyMap::Unknown);

        let small = CellField {
            engine_frame: 2,
            sampled_ns: 2,
            cols: 5,
            rows: 5,
            cell_px: 40,
            screen_w: 200,
            screen_h: 200,
            cells: {
                let mut cells = vec![cell(0.4, 6.0, 0.0); 25];
                cells[0].cb = 6.0 + (SIG_DIRTY * 0.5) / 12.0;
                cells
            },
        };
        assert_eq!(regions_since(Some(&prev), &small, &[]), DirtyMap::Clean);

        let gated = CellField {
            engine_frame: 2,
            sampled_ns: 2,
            cols: 5,
            rows: 5,
            cell_px: 40,
            screen_w: 200,
            screen_h: 200,
            cells: {
                let mut cells = vec![cell(0.4, 6.0, 0.0); 25];
                cells[0].cb = 5.0;
                cells
            },
        };
        assert_eq!(regions_since(Some(&prev), &gated, &[]), DirtyMap::Clean);

        let reshaped = CellField {
            engine_frame: 2,
            sampled_ns: 2,
            cols: 25,
            rows: 1,
            cell_px: 40,
            screen_w: 1000,
            screen_h: 40,
            cells: vec![cell(0.4, 6.0 + SIG_DIRTY / 12.0, 0.0); 25],
        };
        assert_eq!(regions_since(Some(&prev), &reshaped, &[]), DirtyMap::Unknown);

        assert!(matches!(regions_since(Some(&prev), &curr, &[]), DirtyMap::Regions(_)));
    }

    #[test]
    fn hp3_the_published_pair_is_the_field_and_the_one_it_replaced() {
        let mut mem = FieldMemory::new();
        mem.observe(grid_of(2, 2, 1, 10, cell(0.4, 6.0, 0.0)));
        mem.observe(grid_of(2, 2, 2, 20, cell(0.4, 6.0, 0.0)));
        let (prev, curr) = mem.slot.pair().expect("pair");
        let prev = prev.expect("replaced field");
        assert_eq!(prev.engine_frame, 1);
        assert_eq!(curr.engine_frame, 2);
        assert_eq!(region_read(Some(&prev), &curr, &[]).map, DirtyMap::Clean);

        mem.observe(grid_of(4, 1, 3, 30, cell(0.4, 6.0, 0.0)));
        assert!(mem.slot.pair().is_none());
        mem.observe(grid_of(4, 1, 4, 40, cell(0.4, 6.0, 0.0)));
        let (prev, curr) = mem.slot.pair().expect("field after the change");
        assert!(prev.is_none());
        assert_eq!(curr.engine_frame, 4);
        assert_eq!(region_read(prev.as_deref(), &curr, &[]).map, DirtyMap::Unknown);

        mem.invalidate();
        assert!(mem.slot.pair().is_none());
    }

    fn term(text: f32, color: f32, edge: f32) -> PictureTerm {
        PictureTerm { text, color, edge }
    }

    #[test]
    fn hp4_picture_seed_is_low_text_and_chroma_or_edge() {
        assert_eq!(TEXT_MAX, 0.20);
        assert_eq!(COLOR_MIN, 0.25);
        assert_eq!(EDGE_MIN, 0.50);
        let measured = cell(0.4, 6.0, 0.0);
        assert!(picture_seed(&measured, &term(0.19, 0.25, 0.0)));
        assert!(!picture_seed(&measured, &term(0.20, 0.25, 0.0)));
        assert!(!picture_seed(&measured, &term(0.0, 0.249, 0.499)));
        assert!(picture_seed(&measured, &term(0.0, 0.0, 0.50)));
        assert!(!picture_seed(&cell(-1.0, 0.0, 0.0), &term(0.0, 1.0, 1.0)));
        assert!(!picture_seed(&measured, &term(0.0, 0.0, 0.0)));
    }

    fn blocks(cols: u32, rows: u32, screen_w: u32, screen_h: u32, at: &[(u32, u32)]) -> (CellField, Vec<PictureTerm>) {
        let n = (cols * rows) as usize;
        let mut terms = vec![term(0.0, 0.0, 0.0); n];
        for &(c, r) in at {
            terms[(r * cols + c) as usize] = term(0.0, 0.25, 0.0);
        }
        let field = CellField {
            engine_frame: 1,
            sampled_ns: 1,
            cols,
            rows,
            cell_px: 40,
            screen_w,
            screen_h,
            cells: vec![cell(0.4, 6.0, 0.0); n],
        };
        (field, terms)
    }

    fn rects_of(cols: u32, rows: u32, screen_w: u32, screen_h: u32, at: &[(u32, u32)], discs: &[((i32, i32), i32)]) -> PictureProposal {
        let (field, terms) = blocks(cols, rows, screen_w, screen_h, at);
        picture_regions(&terms, &field, discs)
    }

    fn fill_block(c0: u32, r0: u32, cw: u32, ch: u32) -> Vec<(u32, u32)> {
        let mut cells = Vec::new();
        for r in r0..r0 + ch {
            for c in c0..c0 + cw {
                cells.push((c, r));
            }
        }
        cells
    }

    #[test]
    fn hp4_solid_blocks_rings_gaps_and_the_cap() {
        assert_eq!(MIN_W, 160);
        assert_eq!(MIN_H, 120);
        assert_eq!(FILL, 0.60);
        assert_eq!(MAX_PICTURES, 4);

        let mut two = fill_block(0, 0, 4, 3);
        two.extend(fill_block(5, 0, 4, 3));
        let proposal = rects_of(9, 3, 360, 120, &two, &[]);
        assert_eq!(proposal.seeds, 24);
        assert!(!proposal.capped);
        assert_eq!(
            proposal.regions.iter().map(|region| region.rect).collect::<Vec<_>>(),
            vec![PixelRect { x: 0, y: 0, w: 160, h: 120 }, PixelRect { x: 200, y: 0, w: 160, h: 120 }],
        );

        let small = rects_of(3, 2, 120, 80, &fill_block(0, 0, 3, 2), &[]);
        assert_eq!(small.seeds, 6);
        assert!(small.regions.is_empty());

        let mut ring = Vec::new();
        for r in 0..6 {
            for c in 0..8 {
                if c == 0 || c == 7 || r == 0 || r == 5 {
                    ring.push((c, r));
                }
            }
        }
        let hollow = rects_of(8, 6, 320, 240, &ring, &[]);
        assert_eq!(hollow.seeds, 24);
        assert!(hollow.regions.is_empty(), "fill under 0.60 stays out");

        let mut diagonal = fill_block(0, 0, 4, 3);
        diagonal.extend(fill_block(4, 3, 4, 3));
        let gap = rects_of(8, 6, 320, 240, &diagonal, &[]);
        assert_eq!(gap.regions.len(), 2, "a diagonal gap is not 4-connected");
        assert_eq!(gap.regions[0].rect, PixelRect { x: 0, y: 0, w: 160, h: 120 });
        assert_eq!(gap.regions[1].rect, PixelRect { x: 160, y: 120, w: 160, h: 120 });

        let covered = rects_of(4, 3, 160, 120, &fill_block(0, 0, 4, 3), &[((0, 0), 40)]);
        assert_eq!(covered.seeds, 11);
        assert_eq!(covered.regions.len(), 1);
        assert!(!covered.regions[0].ids.contains(&0));
        assert!(rects_of(1, 1, 40, 40, &[(0, 0)], &[((0, 0), 40)]).seeds == 0);

        // The right edge of the first box is only its top row, so the second box shares that edge
        // without a 4-connected cell.
        let mut edge = fill_block(0, 0, 6, 4);
        for r in 1..4 {
            edge.retain(|&(c, row)| !((c == 4 || c == 5) && row == r));
        }
        edge.extend(fill_block(6, 1, 4, 3));
        let joined = rects_of(10, 4, 400, 160, &edge, &[]);
        assert_eq!(joined.seeds, 30);
        assert_eq!(joined.regions.len(), 1);
        assert_eq!(joined.regions[0].rect, PixelRect { x: 0, y: 0, w: 400, h: 160 });

        // A thick ring and a block in its hole overlap as rectangles and are not 4-connected.
        let mut frame = Vec::new();
        for r in 0..10 {
            for c in 0..12 {
                if c < 2 || c >= 10 || r < 2 || r >= 8 {
                    frame.push((c, r));
                }
            }
        }
        frame.extend(fill_block(3, 3, 4, 3));
        let nested = rects_of(12, 10, 480, 400, &frame, &[]);
        assert_eq!(nested.regions.len(), 1);
        assert_eq!(nested.regions[0].rect, PixelRect { x: 0, y: 0, w: 480, h: 400 });

        let mut five = Vec::new();
        five.extend(fill_block(0, 0, 4, 3));
        five.extend(fill_block(0, 4, 5, 3));
        five.extend(fill_block(0, 8, 4, 4));
        five.extend(fill_block(0, 13, 6, 3));
        five.extend(fill_block(0, 17, 5, 4));
        let capped = rects_of(6, 21, 240, 840, &five, &[]);
        assert!(capped.capped);
        assert_eq!(capped.regions.len(), 4);
        assert_eq!(
            capped.regions.iter().map(|region| region.rect).collect::<Vec<_>>(),
            vec![
                PixelRect { x: 0, y: 160, w: 200, h: 120 },
                PixelRect { x: 0, y: 320, w: 160, h: 160 },
                PixelRect { x: 0, y: 520, w: 240, h: 120 },
                PixelRect { x: 0, y: 680, w: 200, h: 160 },
            ],
        );
    }

    fn still_grid(frame: u64, cols: u32, rows: u32, drop: Option<(u32, u32)>, luma: f32, cb: f32) -> GridSample {
        let n = (cols * rows) as usize;
        let mut terms = vec![term(0.0, 0.25, 0.0); n];
        if let Some((c, r)) = drop {
            terms[(r * cols + c) as usize] = term(0.0, 0.0, 0.0);
        }
        GridSample {
            engine_frame: frame,
            sampled_ns: frame,
            cols,
            rows,
            cell_px: 40,
            screen_w: cols * 40,
            screen_h: rows * 40,
            cells: vec![cell(luma, cb, 0.0); n],
            terms,
        }
    }

    fn note_still(mem: &mut FieldMemory, frame: u64) -> String {
        mem.observe(still_grid(frame, 4, 3, None, 0.4, 6.0));
        mem.note_pictures(true, &[]).expect("picture line")
    }

    #[test]
    fn hp4_five_still_fields_are_stable_on_the_fifth() {
        assert_eq!(STILL_FRAMES, 5);
        assert_eq!(MOTION_STILL, 0.25);
        let mut mem = FieldMemory::new();
        let first = note_still(&mut mem, 1);
        assert!(first.contains("stable=0"), "{first}");
        for frame in 2..=5 {
            let line = note_still(&mut mem, frame);
            assert!(line.contains("stable=0"), "field {frame}: {line}");
        }
        let fifth = note_still(&mut mem, 6);
        assert_eq!(
            fifth,
            "[pictures] frame=6 seeds=12 regions=1 stable=1 capped=0 bytes=192",
        );
    }

    #[test]
    fn hp4_motion_cb_cell_set_and_a_missing_field_reset_the_run() {
        let step = 0.25f32 / 1.5f32;
        let before = cell(0.0, 6.0, 0.0);
        let moved = cell(step, 6.0, 0.0);
        assert_eq!(cell_motion(&before, &moved), Some(0.25));
        assert!(!seed_still(&before, &moved));
        assert!(seed_still(&moved, &moved));

        let mut mem = FieldMemory::new();
        for frame in 1..=5 {
            mem.observe(still_grid(frame, 4, 3, None, 0.0, 6.0));
            let line = mem.note_pictures(true, &[]).expect("still");
            assert!(line.contains("stable=0"), "{line}");
        }
        let mut shaken = still_grid(6, 4, 3, None, 0.0, 6.0);
        shaken.cells[0].luma = step;
        mem.observe(shaken);
        let line = mem.note_pictures(true, &[]).expect("motion line");
        assert!(line.contains("stable=0"), "{line}");
        let mut follow = still_grid(7, 4, 3, None, 0.0, 6.0);
        follow.cells[0].luma = step;
        mem.observe(follow);
        let after = mem.note_pictures(true, &[]).expect("after motion");
        assert!(after.contains("stable=0"), "motion of 0.25 resets: {after}");

        let mut mem = FieldMemory::new();
        for frame in 1..=5 {
            note_still(&mut mem, frame);
        }
        let ids: Vec<u32> = (0..12).collect();
        let same = still_grid(1, 4, 3, None, 0.4, 6.0);
        let key = picture_key(&ids, &same.cells);
        assert_eq!(key, picture_key(&ids, &same.cells));
        assert_eq!(mem.slot.stored_run(key), 4);
        let mut changed = same.cells.clone();
        changed[0].cb = 6.25;
        assert_ne!(key, picture_key(&ids, &changed));
        let mut fewer = ids.clone();
        fewer.pop();
        assert_ne!(key, picture_key(&fewer, &same.cells));

        mem.observe(still_grid(6, 4, 3, None, 0.4, 6.25));
        let line = mem.note_pictures(true, &[]).expect("cb line");
        assert!(line.contains("stable=0"), "{line}");
        mem.observe(still_grid(7, 4, 3, None, 0.4, 6.25));
        let line = mem.note_pictures(true, &[]).expect("cb follow");
        assert!(line.contains("stable=0"), "a cb change resets: {line}");

        let mut mem = FieldMemory::new();
        for frame in 1..=5 {
            mem.observe(still_grid(frame, 6, 4, None, 0.4, 6.0));
            let line = mem.note_pictures(true, &[]).expect("block");
            assert!(line.contains("stable=0"), "{line}");
        }
        mem.observe(still_grid(6, 6, 4, Some((2, 2)), 0.4, 6.0));
        let line = mem.note_pictures(true, &[]).expect("cell set");
        assert!(line.contains("stable=0"), "a cell-set change resets: {line}");

        let mut mem = FieldMemory::new();
        for frame in 1..=5 {
            note_still(&mut mem, frame);
        }
        assert_eq!(mem.slot.stored_run(key), 4);
        mem.observe(still_grid(8, 1, 1, None, 0.4, 6.0));
        assert!(mem.slot.pair().is_none());
        assert_eq!(mem.slot.stored_run(key), 0, "a cols/rows change resets");

        let mut mem = FieldMemory::new();
        for frame in 1..=5 {
            note_still(&mut mem, frame);
        }
        assert_eq!(mem.slot.stored_run(key), 4);
        mem.invalidate();
        assert_eq!(mem.slot.stored_run(key), 0, "a missing field resets");
    }

    #[test]
    fn hp4_shader_keeps_the_cell_stores_and_names_the_terms_buffer() {
        let heat = include_str!("../shaders/screen_heat.comp");
        let seat = include_str!("../shaders/screen_heat_seat.comp");
        assert!(heat.contains("cells[id].heat = max(heat, 0.0);"));
        assert!(heat.contains("cells[id].luma = mean_l;"));
        assert!(heat.contains("cells[id].cb = sig + 10.0;"));
        assert!(heat.contains("cells[id].cr = mean_cr;"));
        assert!(heat.contains("binding = 2"));
        assert!(!seat.contains("binding = 2"));
        let mut heat = grid(0.5);
        let mut marks = [[0.0; 4]; 3];
        marks[0] = [10.0, 10.0, 20.0, 20.0];
        stamp_visible_marks(&mut heat, 4, 4, 40, &marks, &[]);
        assert_eq!(heat[0], W_MARK_HOT);
    }

    #[test]
    fn hp4_pictures_choice_is_one_only() {
        assert!(pictures_choice(Some("1")));
        assert!(!pictures_choice(None));
        assert!(!pictures_choice(Some("")));
        assert!(!pictures_choice(Some("0")));
        assert!(!pictures_choice(Some("tesseract")));

        let mut mem = FieldMemory::new();
        for frame in 1..=5 {
            note_still(&mut mem, frame);
        }
        let ids: Vec<u32> = (0..12).collect();
        let key = picture_key(&ids, &still_grid(1, 4, 3, None, 0.4, 6.0).cells);
        assert_eq!(mem.slot.stored_run(key), 4);
        mem.observe(still_grid(6, 4, 3, None, 0.4, 6.0));
        assert!(mem.note_pictures(false, &[]).is_none());
        assert_eq!(mem.slot.stored_run(key), 4);
        let line = mem.note_pictures(true, &[]).expect("the off pass did not consume the field");
        assert_eq!(line, "[pictures] frame=6 seeds=12 regions=1 stable=1 capped=0 bytes=192");
    }

    #[test]
    fn hp6_an_unsampled_tick_keeps_the_field() {
        let src = include_str!("screen_heat.rs");
        let start = src.find("fn note_frame_advanced").expect("note_frame_advanced");
        let after = start + "fn note_frame_advanced".len();
        let next = src[after..].find("\n    pub fn ").expect("next fn");
        let body = &src[start..after + next];
        assert!(!body.contains("invalidate_field"), "{body}");

        let mut mem = FieldMemory::new();
        let first = mem.observe(grid_of(2, 2, 7, 70, cell(0.4, 6.0, 0.0)));
        assert!(first.baseline);
        let stored = mem.load().expect("stored field");
        assert_eq!((stored.engine_frame, stored.sampled_ns), (7, 70));
        // The capture tick does not clear the slot. The stamps stay the collect.
        let kept = mem.load().expect("field after the tick");
        assert_eq!((kept.engine_frame, kept.sampled_ns), (7, 70));
        let next_grid = mem.observe(grid_of(2, 2, 8, 80, cell(0.4, 6.0, 0.0)));
        assert!(!next_grid.baseline);
        assert_eq!(mem.load().expect("paired field").engine_frame, 8);
    }

    #[test]
    fn hp6_a_real_clear_still_drops_the_field() {
        let src = include_str!("screen_heat.rs");
        let fail = src.find("pub fn note_failure(").expect("note_failure");
        let invalidate = src[fail..].find("pub fn invalidate_field").expect("invalidate_field");
        assert!(src[fail..fail + invalidate].contains("invalidate_field"));

        let record = src.find("pub fn record(").expect("record");
        let zero = src[record..].find("view.width == 0").expect("zero-size record");
        let zero_at = record + zero;
        assert!(src[zero_at..zero_at + 180].contains("invalidate_field"));

        let mut mem = FieldMemory::new();
        mem.observe(grid_of(2, 2, 1, 10, cell(0.4, 6.0, 0.0)));
        mem.invalidate();
        assert!(mem.load().is_none());
        let after_clear = mem.observe(grid_of(2, 2, 2, 20, cell(0.4, 6.0, 0.0)));
        assert!(after_clear.baseline);

        let mut mem = FieldMemory::new();
        mem.observe(grid_of(2, 2, 1, 10, cell(0.4, 6.0, 0.0)));
        mem.observe(grid_of(2, 2, 2, 20, cell(0.4, 6.0, 0.0)));
        let changed = mem.observe(grid_of(4, 1, 3, 30, cell(0.4, 6.0, 0.0)));
        assert!(changed.baseline);
        assert!(mem.load().is_none());
        let next = mem.observe(grid_of(4, 1, 4, 40, cell(0.4, 6.0, 0.0)));
        assert!(next.baseline);
    }

    fn swap_row(cols: u32, a: u32, b: u32) -> (CellField, CellField) {
        let n = cols as usize;
        let mut prev = vec![cell(0.4, 6.0, 0.0); n];
        let mut curr = vec![cell(0.4, 6.0, 0.0); n];
        prev[b as usize].cb = 8.0;
        curr[a as usize].cb = 8.0;
        let field = |cells: Vec<CellSample>, frame: u64| CellField {
            engine_frame: frame,
            sampled_ns: frame,
            cols,
            rows: 1,
            cell_px: 40,
            screen_w: cols * 40,
            screen_h: 40,
            cells,
        };
        (field(prev, 1), field(curr, 2))
    }

    #[test]
    fn hp7_a_neighbor_swap_is_reordered() {
        assert_eq!(MOVE_RADIUS, 2);
        let (prev, curr) = swap_row(4, 0, 1);
        assert!(reordered_field(&prev, &curr, &[]));
    }

    #[test]
    fn hp7_radius_two_matches_and_three_does_not() {
        let (prev, curr) = swap_row(6, 0, 2);
        assert!(reordered_field(&prev, &curr, &[]));
        let (prev, curr) = swap_row(6, 0, 3);
        assert!(!reordered_field(&prev, &curr, &[]));
    }

    #[test]
    fn hp7_one_donor_cannot_explain_two_claimants() {
        let mut prev = vec![cell(0.4, 6.0, 0.0); 5];
        let mut curr = prev.clone();
        prev[0].cb = 6.0;
        prev[1].cb = 8.0;
        prev[2].cb = 7.0;
        curr[0].cb = 8.0;
        curr[1].cb = 9.0;
        curr[2].cb = 8.0;
        let field = |cells: Vec<CellSample>| CellField {
            engine_frame: 1,
            sampled_ns: 1,
            cols: 5,
            rows: 1,
            cell_px: 40,
            screen_w: 200,
            screen_h: 40,
            cells,
        };
        assert!(!reordered_field(&field(prev), &field(curr), &[]));
    }

    #[test]
    fn hp7_an_in_place_step_is_not_a_move() {
        let step = SIG_DIRTY / 12.0;
        let (prev, curr) = dirty_at(4, 1, 160, 40, &[(1, 0)]);
        assert!(!reordered_field(&prev, &curr, &[]));

        let mut prev = vec![cell(0.4, 6.0, 0.0); 2];
        let mut curr = prev.clone();
        prev[0].cb = 6.0;
        prev[1].cb = 6.0;
        curr[0].cb = 6.0 + step;
        curr[1].cb = 6.0 + step;
        let structure = cell_structure(&prev[0], &curr[0]).expect("measured");
        assert!(structure >= SIG_DIRTY, "the P2 step is dirty, structure {structure}");
        assert!(
            (curr[0].cb - prev[1].cb).abs() * 12.0 >= SIG_DIRTY,
            "the same step is not a signature match"
        );
        let field = |cells: Vec<CellSample>| CellField {
            engine_frame: 1,
            sampled_ns: 1,
            cols: 2,
            rows: 1,
            cell_px: 40,
            screen_w: 80,
            screen_h: 40,
            cells,
        };
        assert!(!reordered_field(&field(prev), &field(curr), &[]));

        let (prev, curr) = swap_row(2, 0, 1);
        assert!(!reordered_field(&prev, &curr, &[((0, 0), 80)]), "a disc center is not a claimant or a donor");
    }
}

fn alloc(
    vk: &VulkanContext,
    req: vk::MemoryRequirements,
    flags: vk::MemoryPropertyFlags,
) -> Result<vk::DeviceMemory, String> {
    let props = unsafe { vk.instance.get_physical_device_memory_properties(vk.physical_device) };
    let mut index = None;
    for i in 0..props.memory_type_count {
        if req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(flags) {
            index = Some(i);
            break;
        }
    }
    let memory_type_index = index.ok_or("no host-visible memory for the heat grid")?;
    let info = vk::MemoryAllocateInfo::default()
        .allocation_size(req.size)
        .memory_type_index(memory_type_index);
    unsafe { vk.device.allocate_memory(&info, None) }.map_err(|e| format!("heat memory: {e:?}"))
}
