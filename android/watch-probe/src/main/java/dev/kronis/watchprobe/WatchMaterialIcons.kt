package dev.kronis.watchprobe

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tan

object WatchMaterialIcons {

    private val svgPaths: Map<String, String> = mapOf(
        "tag-outline" to "M21.41 11.58L12.41 2.58A2 2 0 0 0 11 2H4A2 2 0 0 0 2 4V11A2 2 0 0 0 2.59 12.42L11.59 21.42A2 2 0 0 0 13 22A2 2 0 0 0 14.41 21.41L21.41 14.41A2 2 0 0 0 22 13A2 2 0 0 0 21.41 11.58M13 20L4 11V4H11L20 13M6.5 5A1.5 1.5 0 1 1 5 6.5A1.5 1.5 0 0 1 6.5 5Z",
        "stethoscope" to "M19,8C19.56,8 20,8.43 20,9A1,1 0 0,1 19,10C18.43,10 18,9.55 18,9C18,8.43 18.43,8 19,8M2,2V11C2,13.96 4.19,16.5 7.14,16.91C7.76,19.92 10.42,22 13.5,22A6.5,6.5 0 0,0 20,15.5V11.81C21.16,11.39 22,10.29 22,9A3,3 0 0,0 19,6A3,3 0 0,0 16,9C16,10.29 16.84,11.4 18,11.81V15.41C18,17.91 16,19.91 13.5,19.91C11.5,19.91 9.82,18.7 9.22,16.9C12,16.3 14,13.8 14,11V2H10V5H12V11A4,4 0 0,1 8,15A4,4 0 0,1 4,11V5H6V2H2Z",
        "hospital-building" to "M2,22V7A1,1 0 0,1 3,6H7V2H17V6H21A1,1 0 0,1 22,7V22H14V17H10V22H2M9,4V10H11V8H13V10H15V4H13V6H11V4H9M4,20H8V17H4V20M4,15H8V12H4V15M16,20H20V17H16V20M16,15H20V12H16V15M10,15H14V12H10V15Z",
        "microscope" to "M9.46,6.28L11.05,9C8.47,9.26 6.5,11.41 6.5,14A5,5 0 0,0 11.5,19C13.55,19 15.31,17.77 16.08,16H13.5V14H21.5V16H19.25C18.84,17.57 17.97,18.96 16.79,20H19.5V22H3.5V20H6.21C4.55,18.53 3.5,16.39 3.5,14C3.5,10.37 5.96,7.2 9.46,6.28M12.74,2.07L13.5,3.37L14.36,2.87L17.86,8.93L14.39,10.93L10.89,4.87L11.76,4.37L11,3.07L12.74,2.07Z",
        "heart-pulse" to "M7.5,4A5.5,5.5 0 0,0 2,9.5C2,10 2.09,10.5 2.22,11H6.3L7.57,7.63C7.87,6.83 9.05,6.75 9.43,7.63L11.5,13L12.09,11.58C12.22,11.25 12.57,11 13,11H21.78C21.91,10.5 22,10 22,9.5A5.5,5.5 0 0,0 16.5,4C14.64,4 13,4.93 12,6.34C11,4.93 9.36,4 7.5,4V4M3,12.5A1,1 0 0,0 2,13.5A1,1 0 0,0 3,14.5H5.44L11,20C12,20.9 12,20.9 13,20L18.56,14.5H21A1,1 0 0,0 22,13.5A1,1 0 0,0 21,12.5H13.4L12.47,14.8C12.07,15.81 10.92,15.67 10.55,14.83L8.5,9.5L7.54,11.83C7.39,12.21 7.05,12.5 6.6,12.5H3Z",
        "flask" to "M6,22A3,3 0 0,1 3,19C3,18.4 3.18,17.84 3.5,17.37L9,7.81V6A1,1 0 0,1 8,5V4A2,2 0 0,1 10,2H14A2,2 0 0,1 16,4V5A1,1 0 0,1 15,6V7.81L20.5,17.37C20.82,17.84 21,18.4 21,19A3,3 0 0,1 18,22H6M5,19A1,1 0 0,0 6,20H18A1,1 0 0,0 19,19C19,18.79 18.93,18.59 18.82,18.43L16.53,14.47L14,17L8.93,11.93L5.18,18.43C5.07,18.59 5,18.79 5,19M13,10A1,1 0 0,0 12,11A1,1 0 0,0 13,12A1,1 0 0,0 14,11A1,1 0 0,0 13,10Z",
        "clipboard-check-outline" to "M19,3H14.82C14.4,1.84 13.3,1 12,1C10.7,1 9.6,1.84 9.18,3H5A2,2 0 0,0 3,5V19A2,2 0 0,0 5,21H19A2,2 0 0,0 21,19V5A2,2 0 0,0 19,3M12,3A1,1 0 0,1 13,4A1,1 0 0,1 12,5A1,1 0 0,1 11,4A1,1 0 0,1 12,3M7,7H17V5H19V19H5V5H7V7M7.5,13.5L9,12L11,14L15.5,9.5L17,11L11,17L7.5,13.5Z",
        "file-document-outline" to "M6,2A2,2 0 0,0 4,4V20A2,2 0 0,0 6,22H18A2,2 0 0,0 20,20V8L14,2H6M6,4H13V9H18V20H6V4M8,12V14H16V12H8M8,16V18H13V16H8Z",
        "brain" to "M21.33,12.91C21.42,14.46 20.71,15.95 19.44,16.86L20.21,18.35C20.44,18.8 20.47,19.33 20.27,19.8C20.08,20.27 19.69,20.64 19.21,20.8L18.42,21.05C18.25,21.11 18.06,21.14 17.88,21.14C17.37,21.14 16.89,20.91 16.56,20.5L14.44,18C13.55,17.85 12.71,17.47 12,16.9C11.5,17.05 11,17.13 10.5,17.13C9.62,17.13 8.74,16.86 8,16.34C7.47,16.5 6.93,16.57 6.38,16.56C5.59,16.57 4.81,16.41 4.08,16.11C2.65,15.47 1.7,14.07 1.65,12.5C1.57,11.78 1.69,11.05 2,10.39C1.71,9.64 1.68,8.82 1.93,8.06C2.3,7.11 3,6.32 3.87,5.82C4.45,4.13 6.08,3 7.87,3.12C9.47,1.62 11.92,1.46 13.7,2.75C14.12,2.64 14.56,2.58 15,2.58C16.36,2.55 17.65,3.15 18.5,4.22C20.54,4.75 22,6.57 22.08,8.69C22.13,9.8 21.83,10.89 21.22,11.82C21.29,12.18 21.33,12.54 21.33,12.91M16.33,11.5C16.9,11.57 17.35,12 17.35,12.57A1,1 0 0,1 16.35,13.57H15.72C15.4,14.47 14.84,15.26 14.1,15.86C14.35,15.95 14.61,16 14.87,16.07C20,16 19.4,12.87 19.4,12.82C19.34,11.39 18.14,10.27 16.71,10.33A1,1 0 0,1 15.71,9.33A1,1 0 0,1 16.71,8.33C17.94,8.36 19.12,8.82 20.04,9.63C20.09,9.34 20.12,9.04 20.12,8.74C20.06,7.5 19.5,6.42 17.25,6.21C16,3.25 12.85,4.89 12.85,5.81V5.81C12.82,6.04 13.06,6.53 13.1,6.56A1,1 0 0,1 14.1,7.56C14.1,8.11 13.65,8.56 13.1,8.56V8.56C12.57,8.54 12.07,8.34 11.67,8C11.19,8.31 10.64,8.5 10.07,8.56V8.56C9.5,8.61 9.03,8.21 9,7.66C8.92,7.1 9.33,6.61 9.88,6.56C10.04,6.54 10.82,6.42 10.82,5.79V5.79C10.82,5.13 11.07,4.5 11.5,4C10.58,3.75 9.59,4.08 8.59,5.29C6.75,5 6,5.25 5.45,7.2C4.5,7.67 4,8 3.78,9C4.86,8.78 5.97,8.87 7,9.25C7.5,9.44 7.78,10 7.59,10.54C7.4,11.06 6.82,11.32 6.3,11.13C5.57,10.81 4.75,10.79 4,11.07C3.68,11.34 3.68,11.9 3.68,12.34C3.68,13.08 4.05,13.77 4.68,14.17C5.21,14.44 5.8,14.58 6.39,14.57C6.24,14.31 6.11,14.04 6,13.76C5.81,13.22 6.1,12.63 6.64,12.44C7.18,12.25 7.77,12.54 7.96,13.08C8.36,14.22 9.38,15 10.58,15.13C11.95,15.06 13.17,14.25 13.77,13C14,11.62 15.11,11.5 16.33,11.5M18.33,18.97L17.71,17.67L17,17.83L18,19.08L18.33,18.97M13.68,10.36C13.7,9.83 13.3,9.38 12.77,9.33C12.06,9.29 11.37,9.53 10.84,10C10.27,10.58 9.97,11.38 10,12.19A1,1 0 0,0 11,13.19C11.57,13.19 12,12.74 12,12.19C12,11.92 12.07,11.65 12.23,11.43C12.35,11.33 12.5,11.28 12.66,11.28C13.21,11.31 13.68,10.9 13.68,10.36Z",
        "notebook" to "M3,7V5H5V4C5,2.89 5.9,2 7,2H13V9L15.5,7.5L18,9V2H19C20.05,2 21,2.95 21,4V20C21,21.05 20.05,22 19,22H7C5.95,22 5,21.05 5,20V19H3V17H5V13H3V11H5V7H3M7,11H5V13H7V11M7,7V5H5V7H7M7,19V17H5V19H7Z",
        "book-open-variant" to "M12 21.5C10.65 20.65 8.2 20 6.5 20C4.85 20 3.15 20.3 1.75 21.05C1.65 21.1 1.6 21.1 1.5 21.1C1.25 21.1 1 20.85 1 20.6V6C1.6 5.55 2.25 5.25 3 5C4.11 4.65 5.33 4.5 6.5 4.5C8.45 4.5 10.55 4.9 12 6C13.45 4.9 15.55 4.5 17.5 4.5C18.67 4.5 19.89 4.65 21 5C21.75 5.25 22.4 5.55 23 6V20.6C23 20.85 22.75 21.1 22.5 21.1C22.4 21.1 22.35 21.1 22.25 21.05C20.85 20.3 19.15 20 17.5 20C15.8 20 13.35 20.65 12 21.5M12 8V19.5C13.35 18.65 15.8 18 17.5 18C18.7 18 19.9 18.15 21 18.5V7C19.9 6.65 18.7 6.5 17.5 6.5C15.8 6.5 13.35 7.15 12 8M13 11.5C14.11 10.82 15.6 10.5 17.5 10.5C18.41 10.5 19.26 10.59 20 10.78V9.23C19.13 9.08 18.29 9 17.5 9C15.73 9 14.23 9.28 13 9.84V11.5M17.5 11.67C15.79 11.67 14.29 11.93 13 12.46V14.15C14.11 13.5 15.6 13.16 17.5 13.16C18.54 13.16 19.38 13.24 20 13.4V11.9C19.13 11.74 18.29 11.67 17.5 11.67M20 14.57C19.13 14.41 18.29 14.33 17.5 14.33C15.67 14.33 14.17 14.6 13 15.13V16.82C14.11 16.16 15.6 15.83 17.5 15.83C18.54 15.83 19.38 15.91 20 16.07V14.57Z",
        "book-open-page-variant" to "M19 2L14 6.5V17.5L19 13V2M6.5 5C4.55 5 2.45 5.4 1 6.5V21.16C1 21.41 1.25 21.66 1.5 21.66C1.6 21.66 1.65 21.59 1.75 21.59C3.1 20.94 5.05 20.5 6.5 20.5C8.45 20.5 10.55 20.9 12 22C13.35 21.15 15.8 20.5 17.5 20.5C19.15 20.5 20.85 20.81 22.25 21.56C22.35 21.61 22.4 21.59 22.5 21.59C22.75 21.59 23 21.34 23 21.09V6.5C22.4 6.05 21.75 5.75 21 5.5V19C19.9 18.65 18.7 18.5 17.5 18.5C15.8 18.5 13.35 19.15 12 20V6.5C10.55 5.4 8.45 5 6.5 5Z",
        "school" to "M12,3L1,9L12,15L21,10.09V17H23V9M5,13.18V17.18L12,21L19,17.18V13.18L12,17L5,13.18Z",
        "lightbulb-outline" to "M12,2A7,7 0 0,1 19,9C19,11.38 17.81,13.47 16,14.74V17A1,1 0 0,1 15,18H9A1,1 0 0,1 8,17V14.74C6.19,13.47 5,11.38 5,9A7,7 0 0,1 12,2M9,21V20H15V21A1,1 0 0,1 14,22H10A1,1 0 0,1 9,21M12,4A5,5 0 0,0 7,9C7,11.05 8.23,12.81 10,13.58V16H14V13.58C15.77,12.81 17,11.05 17,9A5,5 0 0,0 12,4Z",
        "video" to "M17,10.5V7A1,1 0 0,0 16,6H4A1,1 0 0,0 3,7V17A1,1 0 0,0 4,18H16A1,1 0 0,0 17,17V13.5L21,17.5V6.5L17,10.5Z",
        "code-tags" to "M14.6,16.6L19.2,12L14.6,7.4L16,6L22,12L16,18L14.6,16.6M9.4,16.6L4.8,12L9.4,7.4L8,6L2,12L8,18L9.4,16.6Z",
        "laptop" to "M4,6H20V16H4M20,18A2,2 0 0,0 22,16V6C22,4.89 21.1,4 20,4H4C2.89,4 2,4.89 2,6V16A2,2 0 0,0 4,18H0V20H24V18H20Z",
        "email-outline" to "M22 6C22 4.9 21.1 4 20 4H4C2.9 4 2 4.9 2 6V18C2 19.1 2.9 20 4 20H20C21.1 20 22 19.1 22 18V6M20 6L12 11L4 6H20M20 18H4V8L12 13L20 8V18Z",
        "account-group" to "M12,5.5A3.5,3.5 0 0,1 15.5,9A3.5,3.5 0 0,1 12,12.5A3.5,3.5 0 0,1 8.5,9A3.5,3.5 0 0,1 12,5.5M5,8C5.56,8 6.08,8.15 6.53,8.42C6.38,9.85 6.8,11.27 7.66,12.38C7.16,13.34 6.16,14 5,14A3,3 0 0,1 2,11A3,3 0 0,1 5,8M19,8A3,3 0 0,1 22,11A3,3 0 0,1 19,14C17.84,14 16.84,13.34 16.34,12.38C17.2,11.27 17.62,9.85 17.47,8.42C17.92,8.15 18.44,8 19,8M5.5,18.25C5.5,16.18 8.41,14.5 12,14.5C15.59,14.5 18.5,16.18 18.5,18.25V20H5.5V18.25M0,20V18.5C0,17.11 1.89,15.94 4.45,15.6C3.86,16.28 3.5,17.22 3.5,18.25V20H0M24,20H20.5V18.25C20.5,17.22 20.14,16.28 19.55,15.6C22.11,15.94 24,17.11 24,18.5V20Z",
        "briefcase" to "M10,2H14A2,2 0 0,1 16,4V6H20A2,2 0 0,1 22,8V19A2,2 0 0,1 20,21H4C2.89,21 2,20.1 2,19V8C2,6.89 2.89,6 4,6H8V4C8,2.89 8.89,2 10,2M14,6V4H10V6H14Z",
        "hammer-wrench" to "M13.78 15.3L19.78 21.3L21.89 19.14L15.89 13.14L13.78 15.3M17.5 10.1C17.11 10.1 16.69 10.05 16.36 9.91L4.97 21.25L2.86 19.14L10.27 11.74L8.5 9.96L7.78 10.66L6.33 9.25V12.11L5.63 12.81L2.11 9.25L2.81 8.55H5.62L4.22 7.14L7.78 3.58C8.95 2.41 10.83 2.41 12 3.58L9.89 5.74L11.3 7.14L10.59 7.85L12.38 9.63L14.2 7.75C14.06 7.42 14 7 14 6.63C14 4.66 15.56 3.11 17.5 3.11C18.09 3.11 18.61 3.25 19.08 3.53L16.41 6.2L17.91 7.7L20.58 5.03C20.86 5.5 21 6 21 6.63C21 8.55 19.45 10.1 17.5 10.1Z",
        "dumbbell" to "M20.57,14.86L22,13.43L20.57,12L17,15.57L8.43,7L12,3.43L10.57,2L9.14,3.43L7.71,2L5.57,4.14L4.14,2.71L2.71,4.14L4.14,5.57L2,7.71L3.43,9.14L2,10.57L3.43,12L7,8.43L15.57,17L12,20.57L13.43,22L14.86,20.57L16.29,22L18.43,19.86L19.86,21.29L21.29,19.86L19.86,18.43L22,16.29L20.57,14.86Z",
        "run" to "M13.5,5.5C14.59,5.5 15.5,4.58 15.5,3.5C15.5,2.38 14.59,1.5 13.5,1.5C12.39,1.5 11.5,2.38 11.5,3.5C11.5,4.58 12.39,5.5 13.5,5.5M9.89,19.38L10.89,15L13,17V23H15V15.5L12.89,13.5L13.5,10.5C14.79,12 16.79,13 19,13V11C17.09,11 15.5,10 14.69,8.58L13.69,7C13.29,6.38 12.69,6 12,6C11.69,6 11.5,6.08 11.19,6.08L6,8.28V13H8V9.58L9.79,8.88L8.19,17L3.29,16L2.89,18L9.89,19.38Z",
        "walk" to "M14.12,10H19V8.2H15.38L13.38,4.87C13.08,4.37 12.54,4.03 11.92,4.03C11.74,4.03 11.58,4.06 11.42,4.11L6,5.8V11H7.8V7.33L9.91,6.67L6,22H7.8L10.67,13.89L13,17V22H14.8V15.59L12.31,11.05L13.04,8.18M14,3.8C15,3.8 15.8,3 15.8,2C15.8,1 15,0.2 14,0.2C13,0.2 12.2,1 12.2,2C12.2,3 13,3.8 14,3.8Z",
        "food-apple" to "M20,10C22,13 17,22 15,22C13,22 13,21 12,21C11,21 11,22 9,22C7,22 2,13 4,10C6,7 9,7 11,8V5C5.38,8.07 4.11,3.78 4.11,3.78C4.11,3.78 6.77,0.19 11,5V3H13V8C15,7 18,7 20,10Z",
        "coffee" to "M2,21H20V19H2M20,8H18V5H20M20,3H4V13A4,4 0 0,0 8,17H14A4,4 0 0,0 18,13V10H20A2,2 0 0,0 22,8V5C22,3.89 21.1,3 20,3Z",
        "car" to "M5,11L6.5,6.5H17.5L19,11M17.5,16A1.5,1.5 0 0,1 16,14.5A1.5,1.5 0 0,1 17.5,13A1.5,1.5 0 0,1 19,14.5A1.5,1.5 0 0,1 17.5,16M6.5,16A1.5,1.5 0 0,1 5,14.5A1.5,1.5 0 0,1 6.5,13A1.5,1.5 0 0,1 8,14.5A1.5,1.5 0 0,1 6.5,16M18.92,6C18.72,5.42 18.16,5 17.5,5H6.5C5.84,5 5.28,5.42 5.08,6L3,12V20A1,1 0 0,0 4,21H5A1,1 0 0,0 6,20V19H18V20A1,1 0 0,0 19,21H20A1,1 0 0,0 21,20V12L18.92,6Z",
        "sleep" to "M23,12H17V10L20.39,6H17V4H23V6L19.62,10H23V12M15,16H9V14L12.39,10H9V8H15V10L11.62,14H15V16M7,20H1V18L4.39,14H1V12H7V14L3.62,18H7V20Z",
        "headphones" to "M12,1C7,1 3,5 3,10V17A3,3 0 0,0 6,20H9V12H5V10A7,7 0 0,1 12,3A7,7 0 0,1 19,10V12H15V20H18A3,3 0 0,0 21,17V10C21,5 16.97,1 12,1Z",
        "music" to "M21,3V15.5A3.5,3.5 0 0,1 17.5,19A3.5,3.5 0 0,1 14,15.5A3.5,3.5 0 0,1 17.5,12C18.04,12 18.55,12.12 19,12.34V6.47L9,8.6V17.5A3.5,3.5 0 0,1 5.5,21A3.5,3.5 0 0,1 2,17.5A3.5,3.5 0 0,1 5.5,14C6.04,14 6.55,14.12 7,14.34V6L21,3Z",
        "gamepad-variant" to "M7,6H17A6,6 0 0,1 23,12A6,6 0 0,1 17,18C15.22,18 13.63,17.23 12.53,16H11.47C10.37,17.23 8.78,18 7,18A6,6 0 0,1 1,12A6,6 0 0,1 7,6M6,9V11H4V13H6V15H8V13H10V11H8V9H6M15.5,12A1.5,1.5 0 0,0 14,13.5A1.5,1.5 0 0,0 15.5,15A1.5,1.5 0 0,0 17,13.5A1.5,1.5 0 0,0 15.5,12M18.5,9A1.5,1.5 0 0,0 17,10.5A1.5,1.5 0 0,0 18.5,12A1.5,1.5 0 0,0 20,10.5A1.5,1.5 0 0,0 18.5,9Z"
    )

    private val parsedCache = ConcurrentHashMap<String, Path>()

    fun defaultIconFor(nameOrTitle: String?): String {
        val raw = nameOrTitle?.trim()?.lowercase(Locale.US).orEmpty()
        return when {
            raw == "coding" || raw.contains("code") -> "code-tags"
            raw.contains("microscop") -> "microscope"
            raw.contains("rounds") -> "stethoscope"
            raw.contains("hospital") || raw.contains("clinical") -> "hospital-building"
            raw.contains("patholog") || raw.contains("lab") -> "flask"
            raw.contains("admin") -> "clipboard-check-outline"
            raw.contains("exam") -> "brain"
            raw.contains("anki") -> "notebook"
            raw.contains("recall") -> "lightbulb-outline"
            raw.contains("video") || raw.contains("lecture") -> "video"
            raw.contains("reading.physical") || raw.contains("physical") -> "book-open-variant"
            raw.contains("reading.pdf") || raw.contains("pdf") -> "book-open-page-variant"
            raw.contains("reading") || raw.contains("study") -> "school"
            raw.contains("wood") || raw.contains("craft") -> "hammer-wrench"
            raw.contains("workout") || raw.contains("gym") -> "dumbbell"
            raw.contains("run") -> "run"
            raw.contains("walk") -> "walk"
            raw.contains("meal") || raw.contains("food") -> "food-apple"
            raw.contains("rest") || raw.contains("break") || raw.contains("coffee") -> "coffee"
            raw.contains("commut") || raw.contains("driv") -> "car"
            raw.contains("sleep") -> "sleep"
            raw.contains("music") -> "music"
            raw.contains("audio") -> "headphones"
            raw.contains("gam") -> "gamepad-variant"
            raw.contains("email") -> "email-outline"
            raw.contains("meeting") -> "account-group"
            raw.contains("chore") || raw.contains("cook") -> "briefcase"
            else -> "tag-outline"
        }
    }

    fun resolveName(icon: String?, fallbackNameOrTitle: String? = null): String {
        val key = icon?.trim()?.lowercase(Locale.US).orEmpty()
        if (svgPaths.containsKey(key)) return key
        return defaultIconFor(fallbackNameOrTitle)
    }

    private val numRegex = Regex("-?(?:\\d+\\.?\\d*|\\.\\d+)(?:[eE][+-]?\\d+)?")

    private fun basePathFor(iconKey: String, overridePath: String? = null): Path {
        val rawCustom = overridePath?.trim().orEmpty()
        if (rawCustom.isNotEmpty() && !rawCustom.equals("null", ignoreCase = true) && rawCustom.length <= 8192) {
            val cacheKey = "custom:$rawCustom"
            return parsedCache.getOrPut(cacheKey) {
                parseSvgPath(rawCustom)
            }
        }
        return parsedCache.getOrPut(iconKey) {
            val data = svgPaths[iconKey] ?: svgPaths.getValue("tag-outline")
            parseSvgPath(data)
        }
    }

    private fun isPathCmd(ch: Char, prevDigitOrDot: Boolean): Boolean {
        if (!ch.isLetter()) return false
        if ((ch == 'e' || ch == 'E') && prevDigitOrDot) return false
        return true
    }

    private fun parseSvgPath(data: String): Path {
        val path = Path()
        var i = 0
        val n = data.length
        var curX = 0f
        var curY = 0f
        var startX = 0f
        var startY = 0f
        var lastCtrlX = 0f
        var lastCtrlY = 0f
        var prevCmd = ' '

        while (i < n) {
            while (i < n && !data[i].isLetter()) i++
            if (i >= n) break
            val cmd = data[i++]
            val nextStart = i
            while (i < n && !isPathCmd(data[i], i > nextStart && (data[i - 1].isDigit() || data[i - 1] == '.'))) i++
            val args = if (cmd == 'Z' || cmd == 'z') {
                emptyList()
            } else {
                numRegex.findAll(data.substring(nextStart, i))
                    .mapNotNull { it.value.toFloatOrNull() }
                    .toList()
            }
            when (cmd) {
                'M', 'm' -> {
                    val rel = cmd == 'm'
                    var idx = 0
                    while (idx + 1 < args.size) {
                        val x = if (rel) curX + args[idx] else args[idx]
                        val y = if (rel) curY + args[idx + 1] else args[idx + 1]
                        if (idx == 0) {
                            path.moveTo(x, y)
                            startX = x
                            startY = y
                        } else {
                            path.lineTo(x, y)
                        }
                        curX = x
                        curY = y
                        idx += 2
                    }
                }
                'L', 'l' -> {
                    val rel = cmd == 'l'
                    var idx = 0
                    while (idx + 1 < args.size) {
                        curX = if (rel) curX + args[idx] else args[idx]
                        curY = if (rel) curY + args[idx + 1] else args[idx + 1]
                        path.lineTo(curX, curY)
                        idx += 2
                    }
                }
                'H', 'h' -> {
                    val rel = cmd == 'h'
                    for (x in args) {
                        curX = if (rel) curX + x else x
                        path.lineTo(curX, curY)
                    }
                }
                'V', 'v' -> {
                    val rel = cmd == 'v'
                    for (y in args) {
                        curY = if (rel) curY + y else y
                        path.lineTo(curX, curY)
                    }
                }
                'C', 'c' -> {
                    val rel = cmd == 'c'
                    var idx = 0
                    while (idx + 5 < args.size) {
                        val x1 = if (rel) curX + args[idx] else args[idx]
                        val y1 = if (rel) curY + args[idx + 1] else args[idx + 1]
                        val x2 = if (rel) curX + args[idx + 2] else args[idx + 2]
                        val y2 = if (rel) curY + args[idx + 3] else args[idx + 3]
                        val x = if (rel) curX + args[idx + 4] else args[idx + 4]
                        val y = if (rel) curY + args[idx + 5] else args[idx + 5]
                        path.cubicTo(x1, y1, x2, y2, x, y)
                        lastCtrlX = x2
                        lastCtrlY = y2
                        curX = x
                        curY = y
                        idx += 6
                    }
                }
                'S', 's' -> {
                    val rel = cmd == 's'
                    var idx = 0
                    while (idx + 3 < args.size) {
                        val hasCubicCtrl = prevCmd in charArrayOf('C', 'c', 'S', 's')
                        val x1 = if (hasCubicCtrl) 2f * curX - lastCtrlX else curX
                        val y1 = if (hasCubicCtrl) 2f * curY - lastCtrlY else curY
                        val x2 = if (rel) curX + args[idx] else args[idx]
                        val y2 = if (rel) curY + args[idx + 1] else args[idx + 1]
                        val x = if (rel) curX + args[idx + 2] else args[idx + 2]
                        val y = if (rel) curY + args[idx + 3] else args[idx + 3]
                        path.cubicTo(x1, y1, x2, y2, x, y)
                        lastCtrlX = x2
                        lastCtrlY = y2
                        curX = x
                        curY = y
                        prevCmd = cmd
                        idx += 4
                    }
                }
                'Q', 'q' -> {
                    val rel = cmd == 'q'
                    var idx = 0
                    while (idx + 3 < args.size) {
                        val x1 = if (rel) curX + args[idx] else args[idx]
                        val y1 = if (rel) curY + args[idx + 1] else args[idx + 1]
                        val x = if (rel) curX + args[idx + 2] else args[idx + 2]
                        val y = if (rel) curY + args[idx + 3] else args[idx + 3]
                        path.quadTo(x1, y1, x, y)
                        lastCtrlX = x1
                        lastCtrlY = y1
                        curX = x
                        curY = y
                        idx += 4
                    }
                }
                'T', 't' -> {
                    val rel = cmd == 't'
                    var idx = 0
                    while (idx + 1 < args.size) {
                        val hasQuadCtrl = prevCmd in charArrayOf('Q', 'q', 'T', 't')
                        val x1 = if (hasQuadCtrl) 2f * curX - lastCtrlX else curX
                        val y1 = if (hasQuadCtrl) 2f * curY - lastCtrlY else curY
                        val x = if (rel) curX + args[idx] else args[idx]
                        val y = if (rel) curY + args[idx + 1] else args[idx + 1]
                        path.quadTo(x1, y1, x, y)
                        lastCtrlX = x1
                        lastCtrlY = y1
                        curX = x
                        curY = y
                        prevCmd = cmd
                        idx += 2
                    }
                }
                'A', 'a' -> {
                    val rel = cmd == 'a'
                    var idx = 0
                    while (idx + 6 < args.size) {
                        val nx = if (rel) curX + args[idx + 5] else args[idx + 5]
                        val ny = if (rel) curY + args[idx + 6] else args[idx + 6]
                        drawArc(
                            path,
                            curX.toDouble(), curY.toDouble(),
                            nx.toDouble(), ny.toDouble(),
                            args[idx].toDouble(), args[idx + 1].toDouble(),
                            args[idx + 2].toDouble(),
                            args[idx + 3] != 0f,
                            args[idx + 4] != 0f
                        )
                        curX = nx
                        curY = ny
                        idx += 7
                    }
                }
                'Z', 'z' -> {
                    path.close()
                    curX = startX
                    curY = startY
                }
            }
            prevCmd = cmd
        }
        return path
    }

    private fun drawArc(
        p: Path,
        x0: Double,
        y0: Double,
        x1: Double,
        y1: Double,
        aIn: Double,
        bIn: Double,
        thetaDeg: Double,
        isMoreThanHalf: Boolean,
        isPositiveArc: Boolean
    ) {
        if (x0 == x1 && y0 == y1) return
        if (aIn == 0.0 || bIn == 0.0) {
            p.lineTo(x1.toFloat(), y1.toFloat())
            return
        }
        var a = abs(aIn)
        var b = abs(bIn)
        val theta = Math.toRadians(thetaDeg)
        val cosT = cos(theta)
        val sinT = sin(theta)

        val x0p = (x0 * cosT + y0 * sinT) / a
        val y0p = (-x0 * sinT + y0 * cosT) / b
        val x1p = (x1 * cosT + y1 * sinT) / a
        val y1p = (-x1 * sinT + y1 * cosT) / b

        val dx = x0p - x1p
        val dy = y0p - y1p
        val xm = (x0p + x1p) / 2.0
        val ym = (y0p + y1p) / 2.0
        val dsq = dx * dx + dy * dy
        if (dsq == 0.0) return

        var disc = 1.0 / dsq - 1.0 / 4.0
        if (disc < 0.0) {
            val adjust = sqrt(dsq) / 1.99999
            drawArc(p, x0, y0, x1, y1, a * adjust, b * adjust, thetaDeg, isMoreThanHalf, isPositiveArc)
            return
        }
        val s = sqrt(disc)
        val sdx = s * dx
        val sdy = s * dy
        val cx: Double
        val cy: Double
        if (isMoreThanHalf == isPositiveArc) {
            cx = xm - sdy
            cy = ym + sdx
        } else {
            cx = xm + sdy
            cy = ym - sdx
        }
        val eta0 = atan2(y0p - cy, x0p - cx)
        val eta1 = atan2(y1p - cy, x1p - cx)
        var sweep = eta1 - eta0
        if (isPositiveArc != (sweep >= 0)) {
            sweep += if (sweep > 0) -2 * PI else 2 * PI
        }
        val cxFull = cx * a
        val cyFull = cy * b
        val tcx = cxFull * cosT - cyFull * sinT
        val tcy = cxFull * sinT + cyFull * cosT

        arcToBezier(p, tcx, tcy, a, b, x0, y0, theta, eta0, sweep)
    }

    private fun arcToBezier(
        p: Path,
        cx: Double,
        cy: Double,
        a: Double,
        b: Double,
        e1xIn: Double,
        e1yIn: Double,
        theta: Double,
        start: Double,
        sweep: Double
    ) {
        val numSegments = ceil(abs(sweep * 4.0 / PI)).toInt().coerceAtLeast(1)
        var e1x = e1xIn
        var e1y = e1yIn
        val cosT = cos(theta)
        val sinT = sin(theta)
        var eta1 = start
        val e1Cos = cos(eta1)
        val e1Sin = sin(eta1)
        var ep1x = -a * cosT * e1Sin - b * sinT * e1Cos
        var ep1y = -a * sinT * e1Sin + b * cosT * e1Cos
        val anglePerSegment = sweep / numSegments
        val alpha = sin(anglePerSegment) * (sqrt(4.0 + 3.0 * tan(anglePerSegment / 2.0) * tan(anglePerSegment / 2.0)) - 1.0) / 3.0

        for (seg in 0 until numSegments) {
            val eta2 = eta1 + anglePerSegment
            val sinE2 = sin(eta2)
            val cosE2 = cos(eta2)
            val e2x = cx + a * cosT * cosE2 - b * sinT * sinE2
            val e2y = cy + a * sinT * cosE2 + b * cosT * sinE2
            val ep2x = -a * cosT * sinE2 - b * sinT * cosE2
            val ep2y = -a * sinT * sinE2 + b * cosT * cosE2
            val q1x = e1x + alpha * ep1x
            val q1y = e1y + alpha * ep1y
            val q2x = e2x - alpha * ep2x
            val q2y = e2y - alpha * ep2y
            p.cubicTo(
                q1x.toFloat(), q1y.toFloat(),
                q2x.toFloat(), q2y.toFloat(),
                e2x.toFloat(), e2y.toFloat()
            )
            eta1 = eta2
            e1x = e2x
            e1y = e2y
            ep1x = ep2x
            ep1y = ep2y
        }
    }

    fun drawIcon(
        canvas: Canvas,
        icon: String?,
        fallbackNameOrTitle: String?,
        cx: Float,
        cy: Float,
        sizePx: Float,
        color: Int,
        alpha: Int = 255,
        overridePath: String? = null
    ) {
        val key = resolveName(icon, fallbackNameOrTitle)
        val base = basePathFor(key, overridePath)
        val scaled = Path(base)
        val s = sizePx / 24f
        val matrix = Matrix().apply {
            setScale(s, s)
            postTranslate(cx - sizePx / 2f, cy - sizePx / 2f)
        }
        scaled.transform(matrix)

        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
            this.color = color
            this.alpha = alpha.coerceIn(0, 255)
        }
        canvas.drawPath(scaled, paint)
    }

    fun renderBitmap(
        icon: String?,
        fallbackNameOrTitle: String?,
        sizePx: Int,
        color: Int,
        overridePath: String? = null
    ): Bitmap {
        val safeSize = sizePx.coerceAtLeast(16)
        val bmp = Bitmap.createBitmap(safeSize, safeSize, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val pad = safeSize * 0.1f
        val rect = RectF(pad, pad, safeSize - pad, safeSize - pad)
        drawIcon(
            canvas = canvas,
            icon = icon,
            fallbackNameOrTitle = fallbackNameOrTitle,
            cx = rect.centerX(),
            cy = rect.centerY(),
            sizePx = rect.width(),
            color = color,
            overridePath = overridePath
        )
        return bmp
    }
}
