//! Núcleo de dominio puro para **RH Salud Tauri**.
//! Sin dependencias de interfaz gráfica para permitir reutilización futura desde Slint.

pub mod audit;
pub mod auth;
pub mod ci;
pub mod db;
pub mod error;
pub mod excel;
pub mod models;
pub mod money;
pub mod service;

#[cfg(test)]
mod tests;
