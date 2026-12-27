use std::ffi::CStr;
use std::mem;
use std::ptr;

use ash::vk;
use xiara_render::{Rect, RoundedRect};

const STYLE_SHADER_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/style.comp.spv"));
const MAX_ROUNDED_RECTS: usize = 64;

#[derive(Debug, Clone, Copy)]
pub struct ShaderParams {
    pub time: f32,
    pub style_mode: u32,
    pub cursor_pos: [f32; 2],
}

impl Default for ShaderParams {
    fn default() -> Self {
        Self {
            time: 0.0,
            style_mode: 0,
            cursor_pos: [0.0, 0.0],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PushConstants {
    screen_size: [u32; 2],
    rect_origin: [u32; 2],
    rect_size: [u32; 2],
    time: f32,
    style_mode: u32,
    cursor_pos: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RoundedRectsBuffer {
    rect_count: u32,
    _pad: [u32; 3],
    rects: [[f32; 4]; MAX_ROUNDED_RECTS],
    radii: [[f32; 4]; MAX_ROUNDED_RECTS],
    border_colors: [[f32; 4]; MAX_ROUNDED_RECTS],
}

impl Default for RoundedRectsBuffer {
    fn default() -> Self {
        Self {
            rect_count: 0,
            _pad: [0; 3],
            rects: [[0.0; 4]; MAX_ROUNDED_RECTS],
            radii: [[0.0; 4]; MAX_ROUNDED_RECTS],
            border_colors: [[0.0; 4]; MAX_ROUNDED_RECTS],
        }
    }
}

struct GpuBuffer {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: *mut u8,
}

pub struct VulkanMakeup {
    _entry: ash::Entry,
    instance: ash::Instance,
    physical_device: vk::PhysicalDevice,
    device: ash::Device,
    queue: vk::Queue,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    fence: vk::Fence,
    descriptor_set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    in_buf: Option<GpuBuffer>,
    under_buf: Option<GpuBuffer>,
    out_buf: Option<GpuBuffer>,
    rects_buf: Option<GpuBuffer>,
    buf_width: usize,
    buf_height: usize,
    device_name: String,
}

// VulkanMakeup owns its handles and is only used from the compositor thread.
unsafe impl Send for VulkanMakeup {}

impl VulkanMakeup {
    pub fn new() -> Result<Self, String> {
        let entry = unsafe { ash::Entry::load() }
            .map_err(|e| format!("failed to load Vulkan loader: {e}"))?;

        let app_name = c"XiaraUI";
        let engine_name = c"XiaraOS";
        let app_info = vk::ApplicationInfo::default()
            .application_name(app_name)
            .application_version(vk::make_api_version(0, 0, 1, 0))
            .engine_name(engine_name)
            .engine_version(vk::make_api_version(0, 0, 1, 0))
            .api_version(vk::API_VERSION_1_2);

        let create_info = vk::InstanceCreateInfo::default().application_info(&app_info);
        let instance = unsafe { entry.create_instance(&create_info, None) }
            .map_err(|e| format!("vkCreateInstance failed: {e}"))?;

        let devices = unsafe { instance.enumerate_physical_devices() }
            .map_err(|e| format!("vkEnumeratePhysicalDevices failed: {e}"))?;
        if devices.is_empty() {
            unsafe { instance.destroy_instance(None) };
            return Err("no Vulkan physical devices found".to_string());
        }

        let mut best: Option<(i32, vk::PhysicalDevice, u32, String)> = None;
        for pd in devices {
            let props = unsafe { instance.get_physical_device_properties(pd) };
            let qfamilies = unsafe { instance.get_physical_device_queue_family_properties(pd) };
            let Some(q_idx) = qfamilies
                .iter()
                .position(|q| q.queue_flags.contains(vk::QueueFlags::COMPUTE))
            else {
                continue;
            };
            let score = match props.device_type {
                vk::PhysicalDeviceType::DISCRETE_GPU => 40,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 30,
                vk::PhysicalDeviceType::VIRTUAL_GPU => 20,
                vk::PhysicalDeviceType::CPU => 10,
                _ => 5,
            };
            let name = unsafe { CStr::from_ptr(props.device_name.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, pd, q_idx as u32, name));
            }
        }

        let Some((_, physical_device, queue_family_index, device_name)) = best else {
            unsafe { instance.destroy_instance(None) };
            return Err("no Vulkan compute-capable queue family found".to_string());
        };

        let priorities = [1.0f32];
        let queue_info = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family_index)
            .queue_priorities(&priorities)];
        let device_info = vk::DeviceCreateInfo::default().queue_create_infos(&queue_info);
        let device = unsafe { instance.create_device(physical_device, &device_info, None) }
            .map_err(|e| format!("vkCreateDevice failed: {e}"))?;
        let queue = unsafe { device.get_device_queue(queue_family_index, 0) };

        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(queue_family_index)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let command_pool = unsafe { device.create_command_pool(&pool_info, None) }
            .map_err(|e| format!("vkCreateCommandPool failed: {e}"))?;

        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let command_buffer = unsafe { device.allocate_command_buffers(&alloc_info) }
            .map_err(|e| format!("vkAllocateCommandBuffers failed: {e}"))?[0];

        let fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
            .map_err(|e| format!("vkCreateFence failed: {e}"))?;

        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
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
            vk::DescriptorSetLayoutBinding::default()
                .binding(3)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE),
        ];
        let dsl_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let descriptor_set_layout = unsafe { device.create_descriptor_set_layout(&dsl_info, None) }
            .map_err(|e| format!("vkCreateDescriptorSetLayout failed: {e}"))?;

        let pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(4)];
        let dp_info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&pool_sizes);
        let descriptor_pool = unsafe { device.create_descriptor_pool(&dp_info, None) }
            .map_err(|e| format!("vkCreateDescriptorPool failed: {e}"))?;

        let layouts = [descriptor_set_layout];
        let ds_alloc = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(descriptor_pool)
            .set_layouts(&layouts);
        let descriptor_set = unsafe { device.allocate_descriptor_sets(&ds_alloc) }
            .map_err(|e| format!("vkAllocateDescriptorSets failed: {e}"))?[0];

        let push_range = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(mem::size_of::<PushConstants>() as u32)];
        let pl_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&layouts)
            .push_constant_ranges(&push_range);
        let pipeline_layout = unsafe { device.create_pipeline_layout(&pl_info, None) }
            .map_err(|e| format!("vkCreatePipelineLayout failed: {e}"))?;

        let words = spv_to_u32(STYLE_SHADER_SPV)?;
        let sm_info = vk::ShaderModuleCreateInfo::default().code(&words);
        let shader_module = unsafe { device.create_shader_module(&sm_info, None) }
            .map_err(|e| format!("vkCreateShaderModule failed: {e}"))?;

        let entry_name = c"main";
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(shader_module)
            .name(entry_name);
        let cp_info = [vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(pipeline_layout)];
        let pipeline =
            unsafe { device.create_compute_pipelines(vk::PipelineCache::null(), &cp_info, None) }
                .map_err(|(_, e)| format!("vkCreateComputePipelines failed: {e}"))?[0];

        unsafe { device.destroy_shader_module(shader_module, None) };

        let mut this = Self {
            _entry: entry,
            instance,
            physical_device,
            device,
            queue,
            command_pool,
            command_buffer,
            fence,
            descriptor_set_layout,
            descriptor_pool,
            descriptor_set,
            pipeline_layout,
            pipeline,
            in_buf: None,
            under_buf: None,
            out_buf: None,
            rects_buf: None,
            buf_width: 0,
            buf_height: 0,
            device_name,
        };

        let rects_buf = this.create_buffer(mem::size_of::<RoundedRectsBuffer>())?;
        this.rects_buf = Some(rects_buf);
        Ok(this)
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    fn find_memory_type(&self, type_filter: u32, props: vk::MemoryPropertyFlags) -> Result<u32, String> {
        let mem_props = unsafe {
            self.instance
                .get_physical_device_memory_properties(self.physical_device)
        };
        for i in 0..mem_props.memory_type_count {
            if (type_filter & (1 << i)) != 0
                && mem_props.memory_types[i as usize]
                    .property_flags
                    .contains(props)
            {
                return Ok(i);
            }
        }
        Err("no suitable Vulkan host-visible memory type found".to_string())
    }

    fn create_buffer(&self, size: usize) -> Result<GpuBuffer, String> {
        let buf_info = vk::BufferCreateInfo::default()
            .size(size as u64)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buffer = unsafe { self.device.create_buffer(&buf_info, None) }
            .map_err(|e| format!("vkCreateBuffer failed: {e}"))?;
        let reqs = unsafe { self.device.get_buffer_memory_requirements(buffer) };
        let mem_type = self.find_memory_type(
            reqs.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(reqs.size)
            .memory_type_index(mem_type);
        let memory = unsafe { self.device.allocate_memory(&alloc, None) }
            .map_err(|e| format!("vkAllocateMemory failed: {e}"))?;
        unsafe { self.device.bind_buffer_memory(buffer, memory, 0) }
            .map_err(|e| format!("vkBindBufferMemory failed: {e}"))?;
        let mapped = unsafe {
            self.device
                .map_memory(memory, 0, size as u64, vk::MemoryMapFlags::empty())
        }
        .map_err(|e| format!("vkMapMemory failed: {e}"))? as *mut u8;

        Ok(GpuBuffer {
            buffer,
            memory,
            mapped,
        })
    }

    fn destroy_buffer(&self, buf: GpuBuffer) {
        unsafe {
            self.device.unmap_memory(buf.memory);
            self.device.destroy_buffer(buf.buffer, None);
            self.device.free_memory(buf.memory, None);
        }
    }

    fn ensure_size(&mut self, width: usize, height: usize) -> Result<(), String> {
        let needed = width * height * 4;
        if self.buf_width == width && self.buf_height == height && self.in_buf.is_some() {
            return Ok(());
        }
        if let Some(old) = self.in_buf.take() {
            self.destroy_buffer(old);
        }
        if let Some(old) = self.under_buf.take() {
            self.destroy_buffer(old);
        }
        if let Some(old) = self.out_buf.take() {
            self.destroy_buffer(old);
        }

        let in_buf = self.create_buffer(needed)?;
        let under_buf = self.create_buffer(needed)?;
        let out_buf = self.create_buffer(needed)?;
        let rects_buf = self.rects_buf.as_ref().unwrap();
        let rects_size = mem::size_of::<RoundedRectsBuffer>() as u64;

        let in_info = [vk::DescriptorBufferInfo::default()
            .buffer(in_buf.buffer)
            .offset(0)
            .range(needed as u64)];
        let out_info = [vk::DescriptorBufferInfo::default()
            .buffer(out_buf.buffer)
            .offset(0)
            .range(needed as u64)];
        let under_info = [vk::DescriptorBufferInfo::default()
            .buffer(under_buf.buffer)
            .offset(0)
            .range(needed as u64)];
        let rects_info = [vk::DescriptorBufferInfo::default()
            .buffer(rects_buf.buffer)
            .offset(0)
            .range(rects_size)];

        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(self.descriptor_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&in_info),
            vk::WriteDescriptorSet::default()
                .dst_set(self.descriptor_set)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&out_info),
            vk::WriteDescriptorSet::default()
                .dst_set(self.descriptor_set)
                .dst_binding(2)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&under_info),
            vk::WriteDescriptorSet::default()
                .dst_set(self.descriptor_set)
                .dst_binding(3)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&rects_info),
        ];
        unsafe { self.device.update_descriptor_sets(&writes, &[]) };

        self.in_buf = Some(in_buf);
        self.under_buf = Some(under_buf);
        self.out_buf = Some(out_buf);
        self.buf_width = width;
        self.buf_height = height;
        Ok(())
    }

    /// Runs the Vulkan compute shader ONLY on the SCM dirty rectangles,
    /// applying GPU SDF corner rounding to `.xiarauielement` rects + shader makeup.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_makeup(
        &mut self,
        in_rgba: &[u8],
        under_rgba: &[u8],
        out_rgba: &mut [u8],
        width: usize,
        height: usize,
        dirty_rects: &[Rect],
        rounded_rects: &[RoundedRect],
        params: ShaderParams,
    ) -> Result<(), String> {
        if dirty_rects.is_empty() || width == 0 || height == 0 {
            return Ok(());
        }
        let expected = width * height * 4;
        if in_rgba.len() != expected || under_rgba.len() != expected || out_rgba.len() != expected {
            return Err("framebuffer size mismatch in apply_makeup".to_string());
        }
        self.ensure_size(width, height)?;

        let in_ptr = self.in_buf.as_ref().unwrap().mapped;
        let under_ptr = self.under_buf.as_ref().unwrap().mapped;
        let out_ptr = self.out_buf.as_ref().unwrap().mapped;
        let rects_ptr = self.rects_buf.as_ref().unwrap().mapped;

        // Upload rounded rect metadata (up to 64 rects).
        let mut rbuf = RoundedRectsBuffer::default();
        let count = rounded_rects.len().min(MAX_ROUNDED_RECTS);
        rbuf.rect_count = count as u32;
        for (i, rr) in rounded_rects.iter().take(count).enumerate() {
            rbuf.rects[i] = [rr.x, rr.y, rr.w, rr.h];
            rbuf.radii[i] = [rr.radius, rr.border_width, 0.0, 0.0];
            rbuf.border_colors[i] = rr.border_color;
        }
        unsafe {
            ptr::copy_nonoverlapping(
                (&rbuf as *const RoundedRectsBuffer) as *const u8,
                rects_ptr,
                mem::size_of::<RoundedRectsBuffer>(),
            );
        }

        // Copy only dirty rect scanlines into GPU input & under buffers.
        for r in dirty_rects {
            let Some(c) = r.clamp_to_bounds(width, height) else {
                continue;
            };
            let row_bytes = (c.w as usize) * 4;
            for y in c.y..c.bottom() {
                let off = (y as usize * width + c.x as usize) * 4;
                unsafe {
                    ptr::copy_nonoverlapping(in_rgba.as_ptr().add(off), in_ptr.add(off), row_bytes);
                    ptr::copy_nonoverlapping(
                        under_rgba.as_ptr().add(off),
                        under_ptr.add(off),
                        row_bytes,
                    );
                }
            }
        }

        let cb = self.command_buffer;
        unsafe {
            self.device
                .reset_command_buffer(cb, vk::CommandBufferResetFlags::empty())
                .map_err(|e| format!("vkResetCommandBuffer failed: {e}"))?;
            self.device
                .begin_command_buffer(
                    cb,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|e| format!("vkBeginCommandBuffer failed: {e}"))?;

            self.device
                .cmd_bind_pipeline(cb, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            self.device.cmd_bind_descriptor_sets(
                cb,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[self.descriptor_set],
                &[],
            );

            for r in dirty_rects {
                let Some(c) = r.clamp_to_bounds(width, height) else {
                    continue;
                };
                let pc = PushConstants {
                    screen_size: [width as u32, height as u32],
                    rect_origin: [c.x as u32, c.y as u32],
                    rect_size: [c.w as u32, c.h as u32],
                    time: params.time,
                    style_mode: params.style_mode,
                    cursor_pos: params.cursor_pos,
                };
                let pc_bytes = std::slice::from_raw_parts(
                    (&pc as *const PushConstants) as *const u8,
                    mem::size_of::<PushConstants>(),
                );
                self.device.cmd_push_constants(
                    cb,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::COMPUTE,
                    0,
                    pc_bytes,
                );
                let gx = (c.w as u32).div_ceil(16);
                let gy = (c.h as u32).div_ceil(16);
                self.device.cmd_dispatch(cb, gx, gy, 1);
            }

            self.device
                .end_command_buffer(cb)
                .map_err(|e| format!("vkEndCommandBuffer failed: {e}"))?;

            self.device
                .reset_fences(&[self.fence])
                .map_err(|e| format!("vkResetFences failed: {e}"))?;
            let cbs = [cb];
            let submits = [vk::SubmitInfo::default().command_buffers(&cbs)];
            self.device
                .queue_submit(self.queue, &submits, self.fence)
                .map_err(|e| format!("vkQueueSubmit failed: {e}"))?;
            self.device
                .wait_for_fences(&[self.fence], true, u64::MAX)
                .map_err(|e| format!("vkWaitForFences failed: {e}"))?;
        }

        // Copy only dirty rect scanlines back into output RGBA framebuffer.
        for r in dirty_rects {
            let Some(c) = r.clamp_to_bounds(width, height) else {
                continue;
            };
            let row_bytes = (c.w as usize) * 4;
            for y in c.y..c.bottom() {
                let off = (y as usize * width + c.x as usize) * 4;
                unsafe {
                    ptr::copy_nonoverlapping(
                        out_ptr.add(off),
                        out_rgba.as_mut_ptr().add(off),
                        row_bytes,
                    );
                }
            }
        }

        Ok(())
    }
}

impl Drop for VulkanMakeup {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            if let Some(b) = self.in_buf.take() {
                self.destroy_buffer(b);
            }
            if let Some(b) = self.under_buf.take() {
                self.destroy_buffer(b);
            }
            if let Some(b) = self.out_buf.take() {
                self.destroy_buffer(b);
            }
            if let Some(b) = self.rects_buf.take() {
                self.destroy_buffer(b);
            }
            self.device.destroy_pipeline(self.pipeline, None);
            self.device
                .destroy_pipeline_layout(self.pipeline_layout, None);
            self.device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            self.device
                .destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.command_pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

fn spv_to_u32(bytes: &[u8]) -> Result<Vec<u32>, String> {
    if bytes.len() % 4 != 0 {
        return Err("SPIR-V binary length is not a multiple of 4".to_string());
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vulkan_shader_processes_only_dirty_rect() {
        let mut vk = VulkanMakeup::new().expect("Vulkan init failed");
        let w = 64;
        let h = 64;
        let input = vec![120u8; w * h * 4];
        let under = vec![40u8; w * h * 4];
        let mut output = vec![7u8; w * h * 4];

        let dirty = [Rect::new(0, 0, 32, 32)];
        vk.apply_makeup(&input, &under, &mut output, w, h, &dirty, &[], ShaderParams::default())
            .expect("apply_makeup failed");

        let di = (5 * w + 5) * 4;
        assert_eq!(output[di + 3], 255);
        assert_ne!(output[di], 7);

        let ci = (48 * w + 48) * 4;
        assert_eq!(&output[ci..ci + 4], &[7, 7, 7, 7]);
    }

    #[test]
    fn vulkan_sdf_rounds_sharp_element_corners() {
        let mut vk = VulkanMakeup::new().expect("Vulkan init failed");
        let w = 64;
        let h = 64;
        let mut input = Vec::with_capacity(w * h * 4);
        let mut under = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                input.extend_from_slice(&[255, 0, 0, 255]); // sharp red element
                // Tag only top-left corner box with rect_id = 1; leave top-right untagged (0)
                // to verify occluded corners are NEVER rounded.
                let tag = if x < 16 && y < 16 { 1u8 } else { 0u8 };
                under.extend_from_slice(&[0, 0, 255, tag]); // blue background + tag
            }
        }
        let mut output = vec![0u8; w * h * 4];
        let dirty = [Rect::new(0, 0, 64, 64)];
        let rounded = [RoundedRect {
            x: 0.0,
            y: 0.0,
            w: 64.0,
            h: 64.0,
            radius: 16.0,
            border_width: 1.0,
            border_color: [0.22, 0.0, 0.66, 1.0],
        }];

        vk.apply_makeup(
            &input,
            &under,
            &mut output,
            w,
            h,
            &dirty,
            &rounded,
            ShaderParams::default(),
        )
        .expect("apply_makeup failed");

        // Tagged corner (0,0) must be rounded off to blue.
        let corner = (0 * w + 0) * 4;
        assert!(output[corner + 2] > 200 && output[corner] < 40, "expected blue corner, got {:?}", &output[corner..corner + 4]);

        // Untagged top-right corner (63,0) must stay red (simulating an occluding window above it).
        let occluded_corner = (0 * w + 63) * 4;
        assert!(output[occluded_corner] > 200 && output[occluded_corner + 2] < 40, "expected unrounded red occluded corner, got {:?}", &output[occluded_corner..occluded_corner + 4]);

        // Center (32,32) must remain red.
        let center = (32 * w + 32) * 4;
        assert!(output[center] > 200 && output[center + 2] < 40, "expected red center, got {:?}", &output[center..center + 4]);
    }
}
