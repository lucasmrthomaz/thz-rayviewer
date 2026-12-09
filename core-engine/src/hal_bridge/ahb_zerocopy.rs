use crate::hal_bridge::vulkan_context::VulkanHybridContext;

/// Converte um `f32` IEEE-754 para `f16` (IEEE-754 binary16) armazenado em `u16`.
#[inline]
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp == 255 {
        if mant != 0 {
            let payload = ((mant >> 13) as u16).max(1);
            return sign | 0x7e00 | payload;
        }
        return sign | 0x7c00;
    }

    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00;
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let shift = (14 - new_exp) as u32;
        let full_mant = mant | 0x0080_0000;
        let half_mant = (full_mant >> shift) as u16;
        return sign | half_mant;
    }

    let round_bit = (mant >> 12) & 1;
    let frac = ((mant >> 13) + round_bit) as u16;
    if frac >= 0x0400 {
        let bumped_exp = new_exp + 1;
        if bumped_exp >= 31 {
            return sign | 0x7c00;
        }
        return sign | ((bumped_exp as u16) << 10);
    }
    sign | ((new_exp as u16) << 10) | frac
}

/// Empacota pixels RGBA32F em RGBA16F respeitando `row_stride_pixels` da GPU/AHardwareBuffer.
pub fn pack_rgba32f_to_rgba16f(
    src: &[[f32; 4]],
    width: u32,
    height: u32,
    row_stride_pixels: u32,
    dst: &mut [u16],
) {
    let w = width as usize;
    let h = height as usize;
    let stride = row_stride_pixels.max(width) as usize;

    for y in 0..h {
        let src_row_start = y * w;
        let dst_row_start = y * stride * 4;
        if src_row_start + w > src.len() || dst_row_start + w * 4 > dst.len() {
            break;
        }
        for x in 0..w {
            let px = src[src_row_start + x];
            let di = dst_row_start + x * 4;
            dst[di] = f32_to_f16(px[0]);
            dst[di + 1] = f32_to_f16(px[1]);
            dst[di + 2] = f32_to_f16(px[2]);
            dst[di + 3] = f32_to_f16(px[3]);
        }
    }
}

#[cfg(target_os = "android")]
mod platform {
    use super::*;
    use ash::vk;
    use std::ptr::{null_mut, NonNull};

    pub struct AhbZeroCopyBuffer {
        width: u32,
        height: u32,
        stride_pixels: u32,
        buffer: NonNull<ndk_sys::AHardwareBuffer>,
    }

    unsafe impl Send for AhbZeroCopyBuffer {}

    impl AhbZeroCopyBuffer {
        pub fn new(width: u32, height: u32) -> Result<Self, String> {
            let w = width.max(1);
            let h = height.max(1);
            let usage = (ndk_sys::AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN.0
                | ndk_sys::AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE.0)
                as u64;

            let desc = ndk_sys::AHardwareBuffer_Desc {
                width: w,
                height: h,
                layers: 1,
                format: ndk_sys::AHardwareBuffer_Format::AHARDWAREBUFFER_FORMAT_R16G16B16A16_FLOAT.0
                    as u32,
                usage,
                stride: 0,
                rfu0: 0,
                rfu1: 0,
            };

            let mut ptr: *mut ndk_sys::AHardwareBuffer = null_mut();
            let rc = unsafe { ndk_sys::AHardwareBuffer_allocate(&desc, &mut ptr) };
            if rc != 0 || ptr.is_null() {
                return Err(format!("AHardwareBuffer_allocate falhou com rc={rc}"));
            }

            let mut actual_desc: ndk_sys::AHardwareBuffer_Desc = unsafe { std::mem::zeroed() };
            unsafe { ndk_sys::AHardwareBuffer_describe(ptr, &mut actual_desc) };
            let stride_pixels = actual_desc.stride.max(w);

            Ok(Self {
                width: w,
                height: h,
                stride_pixels,
                buffer: unsafe { NonNull::new_unchecked(ptr) },
            })
        }

        pub fn width(&self) -> u32 {
            self.width
        }

        pub fn height(&self) -> u32 {
            self.height
        }

        pub fn stride_pixels(&self) -> u32 {
            self.stride_pixels
        }

        pub fn upload_rgba32f(&mut self, pixels: &[[f32; 4]]) -> Result<(), String> {
            let mut vaddr: *mut std::ffi::c_void = null_mut();
            let lock_rc = unsafe {
                ndk_sys::AHardwareBuffer_lock(
                    self.buffer.as_ptr(),
                    ndk_sys::AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN.0
                        as u64,
                    -1,
                    null_mut(),
                    &mut vaddr,
                )
            };
            if lock_rc != 0 || vaddr.is_null() {
                return Err(format!("AHardwareBuffer_lock falhou com rc={lock_rc}"));
            }

            let total_u16 = (self.stride_pixels as usize) * (self.height as usize) * 4;
            let dst = unsafe { std::slice::from_raw_parts_mut(vaddr.cast::<u16>(), total_u16) };
            pack_rgba32f_to_rgba16f(pixels, self.width, self.height, self.stride_pixels, dst);

            let unlock_rc = unsafe { ndk_sys::AHardwareBuffer_unlock(self.buffer.as_ptr(), null_mut()) };
            if unlock_rc != 0 {
                return Err(format!("AHardwareBuffer_unlock falhou com rc={unlock_rc}"));
            }
            Ok(())
        }

        /// Importa o `AHardwareBuffer` como `wgpu::Texture` via `ash` + `wgpu-hal` (zero-copy).
        ///
        /// # Safety
        /// Deve ser chamado com um `VulkanHybridContext` válido e sincronizado.
        pub unsafe fn try_import_vulkan_texture(
            &mut self,
            ctx: &VulkanHybridContext,
        ) -> Result<wgpu::Texture, String> {
            let imported = ctx.with_raw_instance_and_device(|raw_instance, raw_dev, _phys_dev, _queue| {
                let proc_ptr = raw_instance.get_device_proc_addr(
                    raw_dev.handle(),
                    c"vkGetAndroidHardwareBufferPropertiesANDROID".as_ptr(),
                );
                if proc_ptr.is_none() {
                    return Err("VK_ANDROID_external_memory_android_hardware_buffer indisponivel".to_string());
                }

                let ahb_ext = ash::android::external_memory_android_hardware_buffer::Device::new(
                    raw_instance,
                    raw_dev,
                );

                let mut format_props = vk::AndroidHardwareBufferFormatPropertiesANDROID::default();
                let mut ahb_props = vk::AndroidHardwareBufferPropertiesANDROID::default()
                    .push_next(&mut format_props);
                ahb_ext
                    .get_android_hardware_buffer_properties(self.buffer.as_ptr().cast(), &mut ahb_props)
                    .map_err(|e| format!("vkGetAndroidHardwareBufferPropertiesANDROID falhou: {e}"))?;

                let mut ext_img_info = vk::ExternalMemoryImageCreateInfo::default()
                    .handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);

                let img_info = vk::ImageCreateInfo::default()
                    .push_next(&mut ext_img_info)
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R16G16B16A16_SFLOAT)
                    .extent(vk::Extent3D {
                        width: self.width,
                        height: self.height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED);

                let image = raw_dev
                    .create_image(&img_info, None)
                    .map_err(|e| format!("vkCreateImage AHB falhou: {e}"))?;

                let mem_type_idx = ahb_props.memory_type_bits.trailing_zeros();
                if mem_type_idx >= 32 {
                    raw_dev.destroy_image(image, None);
                    return Err("Nenhum memoryTypeBits valido para AHardwareBuffer".to_string());
                }

                let mut import_info = vk::ImportAndroidHardwareBufferInfoANDROID::default()
                    .buffer(self.buffer.as_ptr().cast());
                let mut dedicated_info = vk::MemoryDedicatedAllocateInfo::default().image(image);
                let alloc_info = vk::MemoryAllocateInfo::default()
                    .push_next(&mut import_info)
                    .push_next(&mut dedicated_info)
                    .allocation_size(ahb_props.allocation_size)
                    .memory_type_index(mem_type_idx);

                let memory = match raw_dev.allocate_memory(&alloc_info, None) {
                    Ok(m) => m,
                    Err(e) => {
                        raw_dev.destroy_image(image, None);
                        return Err(format!("vkAllocateMemory AHB falhou: {e}"));
                    }
                };

                if let Err(e) = raw_dev.bind_image_memory(image, memory, 0) {
                    raw_dev.free_memory(memory, None);
                    raw_dev.destroy_image(image, None);
                    return Err(format!("vkBindImageMemory AHB falhou: {e}"));
                }

                let dev_clone = raw_dev.clone();
                Ok((image, memory, dev_clone))
            });

            let (image, memory, dev_clone) = match imported {
                Some(Ok(v)) => v,
                Some(Err(e)) => return Err(e),
                None => return Err("Handle Vulkan bruto indisponivel".to_string()),
            };

            let size = wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            };
            let hal_desc = wgpu::hal::TextureDescriptor {
                label: Some("ahb_cpu_pathtracer_zerocopy"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::hal::TextureUses::RESOURCE,
                memory_flags: wgpu::hal::MemoryFlags::empty(),
                view_formats: vec![],
            };

            let hal_tex = wgpu::hal::vulkan::Device::texture_from_raw(
                image,
                &hal_desc,
                Some(Box::new(move || {
                    dev_clone.destroy_image(image, None);
                    dev_clone.free_memory(memory, None);
                })),
            );

            let wgpu_desc = wgpu::TextureDescriptor {
                label: Some("ahb_cpu_pathtracer_zerocopy"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            };

            Ok(ctx.device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(hal_tex, &wgpu_desc))
        }
    }

    impl Drop for AhbZeroCopyBuffer {
        fn drop(&mut self) {
            unsafe {
                ndk_sys::AHardwareBuffer_release(self.buffer.as_ptr());
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
mod platform {
    use super::*;

    pub struct AhbZeroCopyBuffer {
        width: u32,
        height: u32,
        stride_pixels: u32,
        staging: Vec<u16>,
    }

    impl AhbZeroCopyBuffer {
        pub fn new(width: u32, height: u32) -> Result<Self, String> {
            let w = width.max(1);
            let h = height.max(1);
            Ok(Self {
                width: w,
                height: h,
                stride_pixels: w,
                staging: vec![0u16; (w * h * 4) as usize],
            })
        }

        pub fn width(&self) -> u32 {
            self.width
        }

        pub fn height(&self) -> u32 {
            self.height
        }

        pub fn stride_pixels(&self) -> u32 {
            self.stride_pixels
        }

        pub fn upload_rgba32f(&mut self, pixels: &[[f32; 4]]) -> Result<(), String> {
            pack_rgba32f_to_rgba16f(
                pixels,
                self.width,
                self.height,
                self.stride_pixels,
                &mut self.staging,
            );
            Ok(())
        }

        /// Stub de host: `AHardwareBuffer` só existe em `target_os = "android"`.
        pub unsafe fn try_import_vulkan_texture(
            &mut self,
            _ctx: &VulkanHybridContext,
        ) -> Result<wgpu::Texture, String> {
            Err("AHardwareBuffer disponivel apenas no Android".to_string())
        }
    }
}

pub use platform::AhbZeroCopyBuffer;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_f32_to_f16_known_values() {
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x8000);
        assert_eq!(f32_to_f16(1.0), 0x3c00);
        assert_eq!(f32_to_f16(-1.0), 0xbc00);
        assert_eq!(f32_to_f16(0.5), 0x3800);
        assert_eq!(f32_to_f16(65504.0), 0x7bff);
        assert_eq!(f32_to_f16(f32::INFINITY), 0x7c00);
        assert_ne!(f32_to_f16(f32::NAN) & 0x7fff, 0x7c00);
        assert_eq!(f32_to_f16(f32::NAN) & 0x7c00, 0x7c00);
    }

    #[test]
    fn test_pack_rgba32f_to_rgba16f_with_stride() {
        let src = vec![
            [1.0, 0.5, 0.0, 1.0],
            [0.0, 1.0, 0.5, 1.0],
            [0.5, 0.0, 1.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
        ];
        // width=2, height=2, stride=4 pixels (padding of 2 pixels per row)
        let mut dst = vec![0xFFFFu16; 4 * 2 * 4];
        pack_rgba32f_to_rgba16f(&src, 2, 2, 4, &mut dst);

        // Row 0, pixel 0
        assert_eq!(&dst[0..4], &[0x3c00, 0x3800, 0x0000, 0x3c00]);
        // Row 0, pixel 1
        assert_eq!(&dst[4..8], &[0x0000, 0x3c00, 0x3800, 0x3c00]);
        // Row 0, stride padding untouched
        assert_eq!(&dst[8..16], &[0xFFFF; 8]);
        // Row 1, pixel 0 starts at index 4 * 4 = 16
        assert_eq!(&dst[16..20], &[0x3800, 0x0000, 0x3c00, 0x3c00]);
        // Row 1, pixel 1
        assert_eq!(&dst[20..24], &[0x3c00, 0x3c00, 0x3c00, 0x3c00]);
    }
}
